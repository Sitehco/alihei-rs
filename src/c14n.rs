//! Canonical XML 1.0 (sin comentarios), RFC: <http://www.w3.org/TR/2001/REC-xml-c14n-20010315>
//!
//! SUNAT exige exactamente esta forma canonica (no la "exclusive c14n") para
//! calcular el digest del documento y para canonicalizar <ds:SignedInfo>
//! antes de firmarlo. La referencia PHP delega esto en `DOMDocument::C14N()`
//! de libxml2; esta es una reimplementacion propia en Rust del mismo algoritmo,
//! restringida a documentos sin comentarios ni instrucciones de
//! procesamiento (el caso de cualquier UBL de SUNAT).

use roxmltree::Node;
use std::collections::BTreeMap;

/// Canonicaliza el subarbol que arranca en `node` (inclusive), asumiendo que
/// `node` es un elemento. Devuelve la forma canonica como bytes UTF-8, lista
/// para hashear o firmar.
///
/// `node` puede ser la raiz del documento (digest del comprobante completo)
/// o cualquier elemento interno (p.ej. <ds:SignedInfo> antes de firmarlo).
pub fn canonicalize(node: Node) -> String {
    canonicalize_with_comments(node, false)
}

/// Igual que `canonicalize`, pero preservando los comentarios del
/// documento cuando `with_comments` es `true`
/// (`http://www.w3.org/TR/2001/REC-xml-c14n-20010315#WithComments`).
/// Usado solo desde `crate::xmldsig::verify_signed_xml`: firmar siempre
/// usa la variante sin comentarios (igual que la referencia PHP).
pub fn canonicalize_with_comments(node: Node, with_comments: bool) -> String {
    let mut out = String::new();
    // Namespaces ya "renderizados" en la salida por un ancestro dentro del
    // subarbol que estamos serializando (prefijo -> uri). Vacio al entrar:
    // toda declaracion heredada de fuera del subarbol se trata como si no
    // estuviera todavia en la salida.
    let mut rendered: BTreeMap<String, String> = BTreeMap::new();
    // En la raiz usada por el llamador, ningun namespace esta "ya
    // literalmente declarado" por el propio nodo en terminos de la regla de
    // "lo que ya traia un ancestro dentro del subarbol" (no hay tal
    // ancestro): por eso la calculamos aparte, con la regla especial de la
    // raiz (usa + declarado), no con la regla de elementos internos.
    let to_render = namespaces_to_render_at_root(node);
    write_element(node, &to_render, &mut rendered, &mut out, true, with_comments);
    out
}

/// Namespaces que deben declararse en la raiz del subarbol que se esta
/// canonicalizando: TODOS los namespaces en-scope en ese punto del
/// documento original, hayan sido o no literalmente declarados ahi, y los
/// use o no el elemento. Esto es lo que hace `DOMNode::C14N()` de libxml al
/// canonicalizar un nodo que no es la raiz del documento (p.ej.
/// <ds:SignedInfo> dentro de un comprobante completo): el eje de namespaces
/// del nodo de partida entra entero al node-set, no solo lo "usado".
fn namespaces_to_render_at_root(node: Node) -> Vec<(String, String)> {
    let mut to_render: Vec<(String, String)> = node
        .namespaces()
        .map(|ns| (ns.name().unwrap_or("").to_string(), ns.uri().to_string()))
        .collect();
    to_render.sort();
    to_render.dedup();
    to_render
}

/// roxmltree resuelve `xmlns:*` directamente a `Node::namespaces()` (el eje
/// de namespaces en-scope) y no los expone via `attributes()`. Para saber si
/// una declaracion de namespace es "propia" de este nodo (y no solo
/// heredada), se compara su conjunto de namespaces en-scope contra el de su
/// elemento padre: lo que aparece aqui pero no alli (con el mismo
/// prefijo+uri) fue declarado o redeclarado en este nodo.
fn declared_on(node: Node, prefix: &str) -> bool {
    let uri = match node.namespaces().find(|ns| ns.name().unwrap_or("") == prefix) {
        Some(ns) => ns.uri().to_string(),
        None => return false,
    };
    match node.parent_element() {
        Some(parent) => !parent
            .namespaces()
            .any(|ns| ns.name().unwrap_or("") == prefix && ns.uri() == uri),
        None => true,
    }
}

fn write_element(
    node: Node,
    to_render: &[(String, String)],
    rendered: &mut BTreeMap<String, String>,
    out: &mut String,
    is_subtree_root: bool,
    with_comments: bool,
) {
    let qname = qualified_name(node);
    out.push('<');
    out.push_str(&qname);

    let owned_to_render: Vec<(String, String)>;
    let to_render: &[(String, String)] = if is_subtree_root {
        to_render
    } else {
        // Elementos internos: solo lo declarado literalmente aqui, y solo si
        // difiere de lo que ya esta renderizado por un ancestro dentro del
        // subarbol (evita redeclarar algo identico).
        let mut v: Vec<(String, String)> = node
            .namespaces()
            .filter_map(|ns| {
                let prefix = ns.name().unwrap_or("").to_string();
                let uri = ns.uri().to_string();
                if declared_on(node, &prefix) && rendered.get(&prefix) != Some(&uri) {
                    Some((prefix, uri))
                } else {
                    None
                }
            })
            .collect();
        v.sort();
        owned_to_render = v;
        &owned_to_render
    };

    for (prefix, uri) in to_render {
        if prefix.is_empty() {
            out.push_str(" xmlns=\"");
        } else {
            out.push_str(" xmlns:");
            out.push_str(prefix);
            out.push_str("=\"");
        }
        out.push_str(&escape_attr(uri));
        out.push('"');
        rendered.insert(prefix.clone(), uri.clone());
    }

    // Atributos "normales" (no xmlns), ordenados por (namespace-uri, nombre
    // local).
    let mut attrs: Vec<_> = node
        .attributes()
        .filter(|a| !is_any_xmlns_decl(a.name(), a.namespace()))
        .collect();
    attrs.sort_by(|a, b| {
        let a_ns = a.namespace().unwrap_or("");
        let b_ns = b.namespace().unwrap_or("");
        a_ns.cmp(b_ns).then_with(|| a.name().cmp(b.name()))
    });
    for attr in attrs {
        out.push(' ');
        out.push_str(&attribute_qualified_name(node, attr));
        out.push_str("=\"");
        out.push_str(&escape_attr(attr.value()));
        out.push('"');
    }

    out.push('>');

    for child in node.children() {
        if child.is_element() {
            write_element(child, &[], rendered, out, false, with_comments);
        } else if child.is_text() {
            out.push_str(&escape_text(child.text().unwrap_or("")));
        } else if with_comments && child.is_comment() {
            out.push_str("<!--");
            out.push_str(child.text().unwrap_or(""));
            out.push_str("-->");
        }
        // PIs: omitidos siempre (no aparecen en ningun UBL/CDR de SUNAT).
    }

    out.push_str("</");
    out.push_str(&qname);
    out.push('>');

    for (prefix, _) in to_render {
        rendered.remove(prefix);
    }
}

fn qualified_name(node: Node) -> String {
    match node.tag_name().namespace() {
        Some(_) => match lookup_prefix(node) {
            Some(prefix) => format!("{}:{}", prefix, node.tag_name().name()),
            None => node.tag_name().name().to_string(),
        },
        None => node.tag_name().name().to_string(),
    }
}

/// roxmltree no expone directamente el prefijo original del elemento; se
/// recupera buscando, entre los namespaces en-scope, el que coincide con la
/// URI resuelta del nombre del nodo.
fn lookup_prefix(node: Node) -> Option<String> {
    let ns_uri = node.tag_name().namespace()?;
    node.namespaces()
        .find(|n| n.uri() == ns_uri)
        .and_then(|n| n.name().map(|s| s.to_string()))
}

fn attribute_qualified_name(node: Node, attr: roxmltree::Attribute) -> String {
    match attr.namespace() {
        Some(ns_uri) => {
            let prefix = node
                .namespaces()
                .find(|n| n.uri() == ns_uri && n.name().is_some())
                .and_then(|n| n.name().map(|s| s.to_string()));
            match prefix {
                Some(p) => format!("{}:{}", p, attr.name()),
                None => attr.name().to_string(),
            }
        }
        None => attr.name().to_string(),
    }
}

/// Exclusive XML Canonicalization, sin lista `InclusiveNamespaces`:
/// <http://www.w3.org/2001/10/xml-exc-c14n#> (`with_comments = false`) o
/// <http://www.w3.org/2001/10/xml-exc-c14n#WithComments> (`true`).
///
/// A diferencia de `canonicalize` (C14N 1.0 inclusivo -- el que usa esta
/// libreria al firmar, igual que la referencia PHP/libxml2
/// `DOMDocument::C14N()`), cada elemento declara solo los namespaces que
/// el mismo o sus atributos usan realmente ("visibly utilized"), no todo
/// el eje de namespaces en scope heredado. Hace falta para
/// `crate::xmldsig::verify_signed_xml`: un CDR real de SUNAT no
/// necesariamente firma con el mismo metodo que usa esta libreria para
/// firmar sus propios comprobantes.
pub fn canonicalize_exclusive(node: Node, with_comments: bool) -> String {
    let mut out = String::new();
    let mut rendered: BTreeMap<String, String> = BTreeMap::new();
    write_element_exclusive(node, &mut rendered, &mut out, with_comments);
    out
}

fn write_element_exclusive(
    node: Node,
    rendered: &mut BTreeMap<String, String>,
    out: &mut String,
    with_comments: bool,
) {
    let qname = qualified_name(node);
    out.push('<');
    out.push_str(&qname);

    // Prefijos "visiblemente utilizados" por este elemento: el suyo propio
    // (si tiene, string vacio = namespace por defecto) y el de cada
    // atributo no-xmlns con prefijo. Los atributos sin prefijo NUNCA estan
    // en el namespace por defecto (regla de XML Namespaces), por eso el
    // namespace por defecto solo se considera usado via el nombre del
    // propio elemento.
    let mut used_prefixes: Vec<String> = vec![lookup_prefix(node).unwrap_or_default()];
    for attr in node.attributes() {
        if is_any_xmlns_decl(attr.name(), attr.namespace()) {
            continue;
        }
        if let Some(ns_uri) = attr.namespace() {
            if let Some(prefix) = node
                .namespaces()
                .find(|n| n.uri() == ns_uri && n.name().is_some())
                .and_then(|n| n.name().map(|s| s.to_string()))
            {
                used_prefixes.push(prefix);
            }
        }
    }
    used_prefixes.sort();
    used_prefixes.dedup();

    let mut to_render: Vec<(String, String)> = Vec::new();
    for prefix in &used_prefixes {
        if let Some(ns) = node.namespaces().find(|n| n.name().unwrap_or("") == prefix.as_str()) {
            let uri = ns.uri().to_string();
            if rendered.get(prefix) != Some(&uri) {
                to_render.push((prefix.clone(), uri));
            }
        }
    }
    to_render.sort();

    for (prefix, uri) in &to_render {
        if prefix.is_empty() {
            out.push_str(" xmlns=\"");
        } else {
            out.push_str(" xmlns:");
            out.push_str(prefix);
            out.push_str("=\"");
        }
        out.push_str(&escape_attr(uri));
        out.push('"');
        rendered.insert(prefix.clone(), uri.clone());
    }

    let mut attrs: Vec<_> = node
        .attributes()
        .filter(|a| !is_any_xmlns_decl(a.name(), a.namespace()))
        .collect();
    attrs.sort_by(|a, b| {
        let a_ns = a.namespace().unwrap_or("");
        let b_ns = b.namespace().unwrap_or("");
        a_ns.cmp(b_ns).then_with(|| a.name().cmp(b.name()))
    });
    for attr in attrs {
        out.push(' ');
        out.push_str(&attribute_qualified_name(node, attr));
        out.push_str("=\"");
        out.push_str(&escape_attr(attr.value()));
        out.push('"');
    }

    out.push('>');

    for child in node.children() {
        if child.is_element() {
            write_element_exclusive(child, rendered, out, with_comments);
        } else if child.is_text() {
            out.push_str(&escape_text(child.text().unwrap_or("")));
        } else if with_comments && child.is_comment() {
            out.push_str("<!--");
            out.push_str(child.text().unwrap_or(""));
            out.push_str("-->");
        }
    }

    out.push_str("</");
    out.push_str(&qname);
    out.push('>');

    for (prefix, _) in &to_render {
        rendered.remove(prefix);
    }
}

fn is_any_xmlns_decl(name: &str, namespace: Option<&str>) -> bool {
    name == "xmlns" || namespace == Some("http://www.w3.org/2000/xmlns/")
}

fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(c),
        }
    }
    out
}

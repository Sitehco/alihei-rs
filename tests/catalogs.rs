use alihei_rs::catalogs::*;

#[test]
fn document_types_used_by_this_library_are_valid() {
    for code in ["01", "03", "07", "08", "09"] {
        assert!(is_valid_document_type(code), "{code} deberia ser valido");
    }
    assert!(!is_valid_document_type("99"));
}

#[test]
fn identity_document_types_used_in_examples_are_valid() {
    for code in ["1", "6"] {
        assert!(is_valid_identity_document_type(code));
    }
    assert!(!is_valid_identity_document_type("Z"));
}

#[test]
fn note_reason_codes_used_in_examples_are_valid() {
    assert!(is_valid_credit_note_reason("01"));
    assert!(!is_valid_credit_note_reason("99"));
    assert!(is_valid_debit_note_reason("01"));
    assert!(!is_valid_debit_note_reason("99"));
}

#[test]
fn transport_and_transfer_codes_used_by_despatch_are_valid() {
    assert!(is_valid_transport_mode("01"));
    assert!(is_valid_transport_mode("02"));
    assert!(!is_valid_transport_mode("03"));
    assert!(is_valid_transfer_reason("01"));
    assert!(!is_valid_transfer_reason("99"));
}

#[test]
fn operation_type_codes_used_by_ubl_are_valid() {
    assert!(is_valid_operation_type("0101"));
    assert!(is_valid_operation_type("1001"));
    assert!(!is_valid_operation_type("9999"));
}

#[test]
fn charge_discount_codes_supported_by_ubl_are_valid() {
    assert!(is_valid_charge_discount_code("00"));
    assert!(is_valid_charge_discount_code("02"));
    assert!(!is_valid_charge_discount_code("99"));
}

#[test]
fn detraction_and_payment_codes_used_in_examples_are_valid() {
    assert!(is_valid_detraction_good_or_service("001"));
    assert!(!is_valid_detraction_good_or_service("999"));
    assert!(is_valid_payment_method("001"));
    assert!(is_valid_payment_method("999"));
    assert!(!is_valid_payment_method("500"));
}

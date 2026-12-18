use crate::settings::ASSISTANT_NAME;
use crate::settings::ASSISTANT_NAME_LONGEST;

use super::*;

#[test]
fn a_name_longer_than_allowed_is_refused() {
    let long = "가".repeat(ASSISTANT_NAME_LONGEST + 1);

    assert!(assistant_named(None, &long).is_err());
    assert_eq!(assistant_named(None, ASSISTANT_NAME).expect("fine"), None);
}

use serde_json::{Map, Value};

use crate::config::CONFIG_VERSION;

type Step = fn(&mut Map<String, Value>);

/// `STEPS[n]` turns version `n` into `n + 1`. The array length ties the list to
/// `CONFIG_VERSION`, so a version bump without a step does not compile.
const STEPS: [Step; CONFIG_VERSION as usize] = [
    // Version 0 is a file without a `version` field; the values are unchanged.
    |_| {},
    // Version 2 adds actions and shortcuts, which a file without them has
    // none of.
    |_| {},
    // Version 3 adds rules, which an older file has none of.
    |_| {},
    // Version 4 adds the random background and themes, which no older file has.
    |_| {},
    // Version 5 adds the Focus condition, the highest id given out, the menu
    // bar options and the pending setup, which no older file has.
    |_| {},
    // Version 6 adds the mode of Settings and gradients. The mode depends on
    // the whole configuration, so it is chosen once that is read.
    |_| {},
];

/// Upgrades `document` in place and returns the version it had. `None` for a
/// document that is not a configuration or comes from a newer app.
pub(super) fn upgrade(document: &mut Value) -> Option<u32> {
    let object = document.as_object_mut()?;
    let found = match object.get("version") {
        Some(version) => u32::try_from(version.as_u64()?).ok()?,
        None => 0,
    };
    let pending = STEPS.get(found as usize..)?;
    for step in pending {
        step(object);
    }
    object.insert("version".to_owned(), CONFIG_VERSION.into());
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_known_versions_are_upgraded() {
        let mut unversioned = json!({ "breaks": [] });
        assert_eq!(upgrade(&mut unversioned), Some(0));
        assert_eq!(unversioned["version"], CONFIG_VERSION);

        assert_eq!(
            upgrade(&mut json!({ "version": CONFIG_VERSION })),
            Some(CONFIG_VERSION)
        );
        assert_eq!(upgrade(&mut json!({ "version": CONFIG_VERSION + 1 })), None);
        assert_eq!(upgrade(&mut json!({ "version": "1" })), None);
        assert_eq!(upgrade(&mut json!([])), None);
    }
}

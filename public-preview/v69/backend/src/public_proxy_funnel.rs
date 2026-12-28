use serde_json::{Value,json};
use std::path::Path;
// No public ingress is advertised until the owner's own verified Funnel configuration exists.
pub(crate) fn snapshot(_root:&Path)->Value{json!({"configured":false,"isRealtime":false})}
#[cfg(test)]mod tests{use super::*;#[test]fn unconfigured_never_returns_endpoint(){assert_eq!(snapshot(Path::new("unused")),json!({"configured":false,"isRealtime":false}));}}

# Agent-VScreen Rust bridge

The deployed interactive Windows queue worker is Rust. It handles the existing nonce-correlated bridge protocol and uses the least privilege required for its mutex. The reviewed native transport implements the local MCP path. These source trees retain placeholder principal and local paths; the production credential, Android app and live configuration are not included. The separate Windows service/task adapter is not migrated by this bridge.

Production validation exercised the Flip 2 virtual display and release without accessing the main screen; no live operation was repeated for this publication.

# Argus collector: local configuration

The source preview has no default project or user profile path. Set WATCHING_DOT_ARGUS_PROJECT_DIR to the absolute local Watching Dot project directory before standalone use. The existing output and directory checks still apply: the collector expects the project's real data directory.

Optionally set WATCHING_DOT_ARGUS_NOTIFIER_PID to the absolute notifier PID file and WATCHING_DOT_ARGUS_RECEIVER_EXE to the absolute native receiver executable. With these unset, the collector does not use the corresponding deployment-specific process match. Do not commit local values.

Fixture runs can set WATCHING_DOT_ARGUS_RECEIVER_EXE when exercising --recognize-runtime-rust. This change is confined to the source preview.

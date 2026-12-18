# Desktop live read-only probe configuration

For the preview command desktop-live --shadow-status, set WATCHING_DOT_OBS_ROOT
to the local OBS capture project directory and WATCHING_DOT_SERVICE_DATA to
the local Watching Dot service-data directory. Both are required and must be
existing absolute drive paths. Network paths and reparse-point directories
are rejected. Files beneath these roots retain the original containment
and size checks. The OBS WebSocket endpoint stays on loopback and this
command accepts only read-only requests.

This does not change the production daemon launcher or its config.

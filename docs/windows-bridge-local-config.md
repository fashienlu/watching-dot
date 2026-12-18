# Windows bridge: local setup

The two preview launchers use a standard 64-bit PowerShell 7 installation and find their scripts next to the launcher. These launchers do not install a task, start a new service, or grant access.

For the interactive bridge, configure these variables in the dedicated Windows account or in the trusted deployment configuration, not in queue files:

- `WATCHING_DOT_BRIDGE_USER`: expected Windows user name. An unset value or a different account rejects requests.
- `WATCHING_DOT_VSCREEN_HELPER`: absolute path to a trusted local virtual-screen helper. The bridge rejects unavailable or relative helper paths.
- `WATCHING_DOT_ADB_DIR`: optional absolute directory for already installed Android platform tools. If unset, use the existing environment.

Keep queue directories writable only by the designated accounts and helper/deployment files non-writable by queue senders. Do not put passwords, pairing data, or private routes into examples. These settings are for the source preview; they are not automatically applied to an existing installation.

The native preview also expects absolute paths in WATCHING_DOT_BRIDGE_ROOT (the trusted bridge working directory), WATCHING_DOT_DEVICE_OWNER_HOME (the enrolled Windows profile, which must match the running profile), and WATCHING_DOT_ADB_EXE (the existing Platform Tools executable). Do not use queue data to set these values. These settings do not replace the paired device identity or the Windows credential checks.

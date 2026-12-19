# Security

rmKeepAwake runs as root on a reMarkable tablet, writes input events to its pen device and installs a system service.
A way to make it write outside the files it names, write input events other than its hover, hold the tablet awake past
its limits, or run something an attacker chose, is a security bug.

Please report one privately with GitHub's **Report a vulnerability** button (Security tab > Advisories), not in a
public issue. Include the version, the tablet model and OS version, and the steps that trigger it. Leave out your own
host names, addresses, device ids and tokens.

Fixes go into `main` and the next release; only the newest release is supported. Releases are published on this
repository's Releases page with a `SHA256SUMS` file; no other download location is the project's.

After a report: an answer within 7 days, and a fix or a plan within 30. A fix is released before its details are
made public; the advisory then names the fixed version and credits the reporter, if they want that. How a fix is
made is in [CONTRIBUTING.md](https://github.com/MaymiPR/rmfakecloud-rs/blob/main/CONTRIBUTING.md#security-fixes).

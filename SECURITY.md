# Reporting a security issue in MiHound

Use [GitHub private vulnerability reporting](https://github.com/DINGDANGMAOUP/mihound/security/advisories/new) to send the maintainers a report. Keep vulnerability details out of public issues and discussions.

Include the affected component and version, your operating system, the impact and the smallest set of steps that reproduces the problem.

- **Rust SDK** — give the `mihound` version from `Cargo.lock` and say whether `local` is enabled.
- **CLI** — include `mihound --version`, the installation method and the mihomo core version if relevant.
- **Legacy mihomo-rs** — specify whether you used the library or the command. For a Homebrew install, run `brew list --versions mihomo-rs`.

The [SDK](https://crates.io/crates/mihound) and [CLI](https://github.com/DINGDANGMAOUP/mihound/releases/latest) have separate release histories. A core version identifies the upstream mihomo process.

Remove controller secrets, subscription URLs, proxy credentials, personal paths and traffic details. Avoid attaching complete profiles, raw logs or the output of `config show`. Use a minimal example with placeholder values.

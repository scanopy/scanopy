# scanopy

Installs and manages [Scanopy](https://scanopy.net) daemons and self-hosted servers. Scanopy discovers your network and keeps its documentation up to date.

```sh
npm install -g scanopy
```

Copy the install command from your Scanopy server, or run a command without installing the package:

```sh
npx scanopy daemon --help
```

Commands that change the system need administrator rights. On Linux, macOS and FreeBSD, `scanopy` asks for them through `sudo`. On Windows, run it from a terminal opened as Administrator.

| Platform | Architectures |
|---|---|
| Linux | x64, arm64 |
| macOS | x64, arm64 |
| Windows | x64, arm64 (Windows 11) |
| FreeBSD | x64 |

[Documentation](https://scanopy.net/docs) · [Source](https://github.com/scanopy/scanopy)

Licensed under AGPL-3.0. [Commercial licenses](https://scanopy.net/pricing) are available.

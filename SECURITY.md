# Security policy

## Reporting a problem

Please report security problems privately through
[GitHub's private vulnerability reporting](https://github.com/BrendanH18/VoxelCraft/security/advisories/new),
not in a public issue. Include what you found, how to reproduce it and what
an attacker could do with it.

The areas that matter most are:

- **The updater.** Installed games download and install updates, and trust
  only releases signed with the keys in
  [`packaging/update-keys.txt`](packaging/update-keys.txt). A way to make
  the game install something it shouldn't is the most serious kind of
  report. See [Updating VoxelCraft](docs/updates.md).
- **LAN and command-line players.** A host accepts connections from LAN
  guests and, with `--agent-listen`, from command-line players. See
  [LAN play](docs/lan.md) and [hosted agents](docs/agents.md).
- **Saves.** Opening a world, including one someone else sent you, should
  never do anything beyond loading that world.

## Supported versions

Fixes go into the next release, and installed games offer it on the title
screen. Only the latest release is supported.

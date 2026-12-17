# Away

Away opens RDP desktops, RemoteApp programs and VNC desktops in the
browser. The optional [physical console](docs/console.md) shows KVM and
Serial over LAN together. You can also [share a session over MCP](docs/mcp.md)
and give a client temporary permission to send input.

See [installation](docs/install.md), [building from source](docs/build.md)
and the [work packages](spec/plan/README.md) for the implementation and
the remaining release checks.
<https://nalet.github.io/away/>

| | In this repository | On the site |
|---|---|---|
| What it is for | [spec/goals](spec/goals/README.md) | [the goal map](https://nalet.github.io/away/spec/goals/map/) |
| What it does, and when | [spec/capabilities](spec/capabilities/README.md) | [the capability map](https://nalet.github.io/away/spec/capabilities/map/) |
| What people expect of it | [expectations](spec/capabilities/expectations.md) | |
| What it leaves out | [what is left out](spec/capabilities/left-out.md) | |
| What it looks like | [spec/screens](spec/screens/README.md) | [all screens](https://nalet.github.io/away/spec/screens/all/) |
| How it is built, and why | [spec/architecture](spec/architecture/README.md) | [the architecture](https://nalet.github.io/away/spec/architecture/) |
| In what order it is built | [spec/plan](spec/plan/README.md) | [the work packages](https://nalet.github.io/away/spec/plan/) |

## Building it

```sh
make          # the program, in target/release/away
make test     # every test of the program
make check    # what the pipeline checks on every change, short of a cluster
```

It needs a Rust compiler, which [rustup](https://rustup.rs/) installs in the
version this repository names. [Building and checking](docs/build.md) says how
to check an image the project published, and [installing](docs/install.md) how
to install one. A security hole is reported [in private](SECURITY.md).

## The model

The specification is a model: tables kept as CSV files under `spec/`, and pages
whose tables and numbers are written from them.

```sh
python3 scripts/model.py           # check the tables, write the pages
python3 scripts/model.py --check   # check only; fails when a page is out of date
```

[Changing the model](docs/model.md) has the steps. The site is in `site/`, and
is published from the main branch.

## Licence

[Mozilla Public License 2.0](LICENSE).

# console-server

The one shared local server behind the console. It serves the web interface over
HTTP and answers every other console program over a unix socket, so the shell,
the editor, the multiplexer and the website all read the same index and talk to
the same terminal sessions.

## Run it

```sh
console-server serve     # start it (the shell starts it by itself)
console-server status
console-server stop
```

`serve` listens on `127.0.0.1:8080` (`CONSOLE_SERVER_PORT` overrides) and serves
`subnet-engine/engine-console/web-interface`. Its state is `~/.local/state/console`: `root`,
`runfile-root`, `web-interface-dir`, `server.sock`, `server.log`.
`CONSOLE_SERVER_SOCKET` overrides the socket path.

## Words

With no argument it prints the list:

```text
console-server serve | ping | status | stop | register NAME MODE |
  unregister NAME | list | dev [NAME...] | dev-status
```

Any other words are one request to the running server. Besides the lifecycle
words, the server answers the index and repository queries the console needs:

```text
load FOLDER     index a folder (the website then serves it)
links PATH      links inside a page
backlinks PATH  what links to it
names           every block name
marks           every mark
rules, facts, cards, routines, coverage, dashboard, practice
resolve NAME, embed NAME, broken
profiles [status|identities|groups|current|token|pair|switch NAME]
```

The `profiles` words answer the same thing as the `/api/profiles` HTTP
endpoints: the local identity server's status, the shell profiles and signed-in
accounts, its groups, the identity of this terminal, a login token, a link to
sign in, and the shell plan for switching profile. `token NAME PASSWORD` logs
in. The identity server (`profiles-identityd`) is started on demand, like AI
mode starts `ollama serve`; its state is under `~/.config/profiles/identity`
(`CONSOLE_PROFILES_DIR` overrides), and it listens on `127.0.0.1:8443`
(`CONSOLE_PROFILES_PORT` overrides).

## Example

Talk to it by hand over the socket - one line in, one line out, keeping the
connection open:

```sh
(printf 'load /root/subnet/subnet-engine\n'; sleep 20) \
  | socat - UNIX-CONNECT:$HOME/.local/state/console/server.sock
```

`/index.db` on the website is 404 until a folder is loaded this way.

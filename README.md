# mm-skills

App de terminal que instala, atualiza e remove as skills do catálogo [ade](https://github.com/lojasmm-pauloborszcz/ade) no Claude Code, Codex, Cursor, Antigravity, Gemini CLI, GitHub Copilot e OpenCode.

Em desenvolvimento: ainda não há executáveis prontos nem instalador. Com Rust instalado:

```sh
cargo run
```

- Nada é gravado antes da confirmação do resumo.
- O app só altera o que ele instalou. Skills editadas ou que já existiam são trocadas apenas se você pedir, com backup.
- Os backups ficam em `~/.local/share/mm-skills/backups` no Linux e `%LOCALAPPDATA%\mm-skills\backups` no Windows.

Para usar outro catálogo, crie `~/.config/mm-skills/config.toml` (no Windows, `%APPDATA%\mm-skills\config.toml`):

```toml
catalogo = "dono/repo"
```

## Desenvolvimento

```sh
cargo test
cargo test -- --ignored           # testes que usam a rede
cargo run --example diagnostico   # mostra ferramentas e skills, sem gravar nada
```

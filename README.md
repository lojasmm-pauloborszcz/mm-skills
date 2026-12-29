# mm-skills

App de terminal que instala, atualiza e remove as skills do catálogo [ade](https://github.com/lojasmm-pauloborszcz/ade) no Claude Code, Codex, Cursor, Antigravity, Gemini CLI, GitHub Copilot e OpenCode.

## Instalar

Linux ou WSL (x64):

```sh
curl -fsSL https://github.com/lojasmm-pauloborszcz/mm-skills/releases/latest/download/install.sh | sh
```

Windows, no PowerShell:

```powershell
irm https://github.com/lojasmm-pauloborszcz/mm-skills/releases/latest/download/install.ps1 | iex
```

Depois, abra um novo terminal e execute `mm-skills`. No WSL e no Windows são instalações separadas, cada uma cuida das ferramentas do próprio lado.

O executável não tem assinatura digital, então o Windows pode exibir um alerta.

## Como funciona

- Nada é gravado antes da confirmação do resumo.
- O app só altera o que ele instalou. Skills editadas ou que já existiam são trocadas apenas se você pedir, com backup.
- O app se atualiza sozinho: baixa a versão nova durante o uso, confere o checksum e a troca ao sair.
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

### Publicar uma versão

1. Em um pull request, altere `version` no `Cargo.toml` e rode `cargo check` para atualizar o `Cargo.lock`.
2. Depois do merge, crie a tag no `main`: `git tag v0.2.0 && git push origin v0.2.0`.

O CI compila, testa os instaladores e publica. Tags e releases não podem ser alteradas depois. Todos recebem a versão automaticamente.

# mm-skills

App de terminal que instala e atualiza as skills do catálogo [ade](https://github.com/lojasmm-pauloborszcz/ade) nas ferramentas de codificação.

Em desenvolvimento. A base está pronta: detecção de ferramentas, leitura do catálogo, hash e registro. A instalação e a interface ainda não existem.

```sh
cargo run --example diagnostico   # mostra ferramentas e skills, sem gravar nada
cargo test
cargo test -- --ignored           # testes que usam a rede
```

#!/bin/sh
# Instala o mm-skills em ~/.local/bin, sem administrador:
#   curl -fsSL https://github.com/lojasmm-pauloborszcz/mm-skills/releases/latest/download/install.sh | sh
set -eu

erro() {
  echo "Erro: $1" >&2
  exit 1
}

baixar() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 2 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    erro "instale o curl e tente de novo"
  fi || erro "não foi possível baixar $1"
}

# Numa função, para que um download interrompido não execute só metade.
instalar() {
  base=${MM_SKILLS_BASE_URL:-https://github.com/lojasmm-pauloborszcz/mm-skills/releases/latest/download}
  arquivo=mm-skills-linux-x64
  pasta=$HOME/.local/bin

  [ "$(uname -s)" = Linux ] || erro "este instalador é para Linux. No Windows, use o PowerShell"
  [ "$(uname -m)" = x86_64 ] || erro "só há versão para processadores x86_64"

  temporaria=$(mktemp -d)
  trap 'rm -rf "$temporaria"' EXIT
  echo "Baixando o mm-skills..."
  baixar "$base/$arquivo" "$temporaria/$arquivo"
  baixar "$base/SHA256SUMS" "$temporaria/SHA256SUMS"
  (
    cd "$temporaria"
    grep "  $arquivo\$" SHA256SUMS >conferir && sha256sum -c conferir >/dev/null 2>&1
  ) || erro "o arquivo baixado não confere. Tente de novo"

  mkdir -p "$pasta"
  # Copia ao lado e renomeia, para poder substituir uma versão em uso.
  novo=$pasta/.mm-skills.$$
  cp "$temporaria/$arquivo" "$novo"
  chmod 755 "$novo"
  mv -f "$novo" "$pasta/mm-skills"
  echo "Instalado: $("$pasta/mm-skills" --version) em $pasta"

  case ":$PATH:" in
  *":$pasta:"*)
    echo "Para abrir, execute: mm-skills"
    return
    ;;
  esac
  linha='export PATH="$HOME/.local/bin:$PATH"'
  case ${SHELL:-} in
  */bash) perfil=$HOME/.bashrc ;;
  */zsh) perfil=$HOME/.zshrc ;;
  *)
    echo "Acrescente $pasta ao PATH do seu terminal e execute: mm-skills"
    return
    ;;
  esac
  if ! grep -Fqx "$linha" "$perfil" 2>/dev/null; then
    printf '\n# mm-skills\n%s\n' "$linha" >>"$perfil"
  fi
  echo "Abra um novo terminal e execute: mm-skills"
}

instalar

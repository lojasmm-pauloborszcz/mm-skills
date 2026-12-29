# Instala o mm-skills para o usuario atual, sem administrador:
#   irm https://github.com/lojasmm-pauloborszcz/mm-skills/releases/latest/download/install.ps1 | iex
# Sem acentos: o PowerShell 5.1 pode ler o texto baixado com outra codificacao.
& {
  $ErrorActionPreference = 'Stop'
  # A barra de progresso deixa o download muito lento no PowerShell 5.1.
  $ProgressPreference = 'SilentlyContinue'
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

  $base = if ($env:MM_SKILLS_BASE_URL) { $env:MM_SKILLS_BASE_URL } else { 'https://github.com/lojasmm-pauloborszcz/mm-skills/releases/latest/download' }
  $arquivo = 'mm-skills-windows-x64.exe'
  $pasta = Join-Path $env:LOCALAPPDATA 'Programs\mm-skills'
  $destino = Join-Path $pasta 'mm-skills.exe'
  if (-not [Environment]::Is64BitOperatingSystem) { throw 'O mm-skills exige Windows de 64 bits.' }

  New-Item -ItemType Directory -Force -Path $pasta | Out-Null
  $novo = Join-Path $pasta "novo-$PID.exe"
  $somas = Join-Path $pasta "novo-$PID.txt"
  try {
    Write-Host 'Baixando o mm-skills...'
    Invoke-WebRequest -UseBasicParsing "$base/$arquivo" -OutFile $novo
    Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS" -OutFile $somas
    $linha = Get-Content $somas | Where-Object { $_.EndsWith("  $arquivo") }
    if (-not $linha -or (Get-FileHash $novo -Algorithm SHA256).Hash -ne ($linha -split ' ')[0]) {
      throw 'O arquivo baixado nao confere. Tente de novo.'
    }
    # Um executavel em uso nao pode ser apagado, mas pode ser renomeado.
    $antigo = "$destino.antigo"
    if (Test-Path $antigo) { Remove-Item $antigo -Force -ErrorAction SilentlyContinue }
    if (Test-Path $destino) { Move-Item $destino $antigo -Force }
    Move-Item $novo $destino
    if (Test-Path $antigo) { Remove-Item $antigo -Force -ErrorAction SilentlyContinue }
  } finally {
    Remove-Item $novo, $somas -Force -ErrorAction SilentlyContinue
  }
  Write-Host "Instalado: $(& $destino --version) em $pasta"

  # Pelo registro, para preservar variaveis como %USERPROFILE% no PATH existente.
  $chave = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
  try {
    $atual = [string]$chave.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    if (($atual -split ';') -notcontains $pasta) {
      $valor = if ($atual) { $atual.TrimEnd(';') + ';' + $pasta } else { $pasta }
      $chave.SetValue('Path', $valor, 'ExpandString')
      # Alterar uma variavel por esta API avisa os programas abertos da mudanca.
      [Environment]::SetEnvironmentVariable('MM_SKILLS_AVISO', '1', 'User')
      [Environment]::SetEnvironmentVariable('MM_SKILLS_AVISO', $null, 'User')
    }
  } finally {
    $chave.Close()
  }
  if (($env:Path -split ';') -notcontains $pasta) { $env:Path += ";$pasta" }
  Write-Host 'Para abrir, execute: mm-skills'
}

# Testa o MSI num Windows descartável, como o do GitHub: instala, troca de versão e desinstala tudo.
# Não rode num computador em uso.
param(
    [Parameter(Mandatory)][string]$Msi,
    [Parameter(Mandatory)][string]$MsiSeguinte,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Registros
)
$ErrorActionPreference = 'Stop'
$app = 'RapinaRemoteSupport'
$nome = 'Rapina Remote Support'
$pasta = "$env:ProgramFiles\$app"
$menu = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs"
$atalhos = @(
    "$menu\$nome\$nome.lnk"
    "$menu\$nome\Desinstalar $nome.lnk"
    "$menu\Startup\$nome Tray.lnk"
    "$env:PUBLIC\Desktop\$nome.lnk"
)
$desinstalar = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$Msi = (Resolve-Path $Msi).Path
$MsiSeguinte = (Resolve-Path $MsiSeguinte).Path
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory $Registros -Force | Out-Null
$Registros = (Resolve-Path $Registros).Path

function Conferir([bool]$certo, [string]$oque) {
    if (-not $certo) { throw "FALHOU: $oque" }
    Write-Host "  ok: $oque"
}

function Rodar-Msi([string]$passo, [string[]]$argumentos, [int]$esperado = 0) {
    Write-Host "== $passo"
    $p = Start-Process msiexec.exe -PassThru -ArgumentList ($argumentos + @('/qn', '/norestart', '/l*v', "`"$Registros\$passo.log`""))
    if (-not $p.WaitForExit(300000)) { throw "${passo}: msiexec não terminou em 5 minutos" }
    Conferir ($p.ExitCode -eq $esperado) "msiexec terminou com $esperado (foi $($p.ExitCode))"
}

function Esperar-Servico([string]$situacao) {
    foreach ($i in 1..180) {
        $s = Get-Service $app -ErrorAction SilentlyContinue
        if (("$($s.Status)" -eq $situacao) -or (-not $s -and $situacao -eq 'nenhum')) { return $true }
        Start-Sleep 1
    }
    return $false
}

function Entradas { @(Get-ItemProperty "$desinstalar\*" | Where-Object { $_.DisplayName -eq $nome }) }

function Conferir-Instalado([string]$versao) {
    Conferir (Test-Path "$pasta\$app.exe") 'arquivos na pasta do aplicativo'
    Conferir (Test-Path "$pasta\flutter_windows.dll") 'bibliotecas na pasta do aplicativo'
    Conferir (Esperar-Servico 'Running') 'serviço em execução'
    $caminho = (Get-CimInstance Win32_Service -Filter "Name='$app'").PathName
    Conferir ($caminho -like "*$pasta\$app.exe*--service*") "serviço aponta para o aplicativo ($caminho)"
    foreach ($a in $atalhos) { Conferir (Test-Path $a) "atalho $a" }
    Conferir (-not (Test-Path "$menu\$nome\Uninstall $nome.lnk")) 'sem o atalho antigo de desinstalar'
    $e = Entradas
    Conferir ($e.Count -eq 1) "uma entrada na lista de programas (são $($e.Count))"
    Conferir ($e[0].DisplayVersion -eq $versao) "versão $versao na lista de programas (é $($e[0].DisplayVersion))"
    Conferir ($e[0].Publisher -eq 'Rapina') 'fabricante Rapina'
    $link = (Get-ItemProperty 'Registry::HKEY_CLASSES_ROOT\rapina\shell\open\command').'(default)'
    Conferir ($link -eq "`"$pasta\$app.exe`" `"%1`"") "link rapina:// ($link)"
}

function Conferir-Removido {
    Conferir (Esperar-Servico 'nenhum') 'serviço removido'
    Conferir (-not (Test-Path "$pasta\$app.exe")) 'aplicativo removido'
    foreach ($a in $atalhos) { Conferir (-not (Test-Path $a)) "sem o atalho $a" }
    Conferir ((Entradas).Count -eq 0) 'fora da lista de programas'
    Conferir (-not (Test-Path 'Registry::HKEY_CLASSES_ROOT\rapina\shell\open\command')) 'link rapina:// removido'
}

# A senha pedida na instalação, com sinais que o Windows Installer trata de modo especial.
$senha = 'Se[nh]a {1} 23'
$config = "$env:windir\ServiceProfiles\LocalService\AppData\Roaming\$app\config"

# Diz onde a gravação parou, sem mostrar valores da configuração.
function Mostrar-Gravacao([string]$passo) {
    Write-Host '-- registro da instalação'
    Select-String -Path "$Registros\$passo.log" -Pattern 'Gravar a senha|GravarSenha' |
        ForEach-Object { Write-Host "  $($_.Line.Replace($senha, '***'))" }
    Write-Host '-- arquivos de configuração'
    $perfis = "$env:windir\ServiceProfiles\*", "$env:windir\System32\config\systemprofile", "$env:SystemDrive\Users\*"
    foreach ($p in $perfis) {
        foreach ($f in @(Get-Item "$p\AppData\Roaming\$app\config\$app*.toml" -Force -ErrorAction SilentlyContinue)) {
            $chaves = foreach ($l in @(Get-Content $f.FullName)) {
                if ($l -match "^(\S+) = ['`"]{2}$") { "$($Matches[1]) (vazio)" } elseif ($l -match '^(\S+) = ') { $Matches[1] }
            }
            Write-Host "  $($f.FullName): $($chaves -join ', ')"
        }
        foreach ($f in @(Get-Item "$p\AppData\Roaming\$app\log\senha-do-instalador\*.log" -Force -ErrorAction SilentlyContinue)) {
            Write-Host "  $($f.FullName)"
            Get-Content $f.FullName -Tail 20 | ForEach-Object { Write-Host "    $($_.Replace($senha, '***'))" }
        }
    }
}

function Conferir-Senha([string]$passo) {
    # O serviço também grava nestes arquivos quando começa.
    foreach ($i in 1..30) {
        $gravada = "$(Get-Content "$config\$app.toml" -Raw -ErrorAction SilentlyContinue)"
        if ($gravada -match '(?m)^password = \S{20,}') { break }
        Start-Sleep 1
    }
    if ($gravada -notmatch '(?m)^password = \S{20,}') { Mostrar-Gravacao $passo }
    Conferir ($gravada -match '(?m)^password = \S{20,}') 'senha permanente gravada, cifrada'
    Conferir (-not $gravada.Contains($senha)) 'senha fora do arquivo de configuração'
    $opcoes = Get-Content "$config\${app}2.toml" -Raw
    Conferir ($opcoes -match "(?m)^approve-mode = .password-click.") 'aceita pela senha ou pelo clique'
    Conferir ($opcoes -match "(?m)^verification-method = .use-permanent-password.") 'usa a senha permanente'
    Conferir (-not (Get-Content "$Registros\$passo.log" -Raw).Contains($senha)) 'senha fora do registro da instalação'
}

function Versao-Do-Msi([string]$arquivo) {
    $i = New-Object -ComObject WindowsInstaller.Installer
    $db = $i.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', $null, $i, @($arquivo, 0))
    $v = $db.GetType().InvokeMember('OpenView', 'InvokeMethod', $null, $db, @("SELECT Value FROM Property WHERE Property='ProductVersion'"))
    $v.GetType().InvokeMember('Execute', 'InvokeMethod', $null, $v, $null) | Out-Null
    $r = $v.GetType().InvokeMember('Fetch', 'InvokeMethod', $null, $v, $null)
    $r.GetType().InvokeMember('StringData', 'GetProperty', $null, $r, 1)
}

$versao = Versao-Do-Msi $Msi
$seguinte = Versao-Do-Msi $MsiSeguinte

Rodar-Msi '0-senha-fraca-recusada' @('/i', "`"$Msi`"", 'LAUNCH_TRAY_APP=N', 'SENHA=fraca') 1603
Conferir-Removido

Rodar-Msi '1-instalacao-limpa' @('/i', "`"$Msi`"", 'LAUNCH_TRAY_APP=N', "SENHA=`"$senha`"")
Conferir-Instalado $versao
Conferir-Senha '1-instalacao-limpa'

Rodar-Msi '2-troca-que-falha' @('/i', "`"$MsiSeguinte`"", 'LAUNCH_TRAY_APP=N', 'WIXFAILWHENDEFERRED=1') 1603
Conferir-Instalado $versao

Rodar-Msi '3-troca-de-versao' @('/i', "`"$MsiSeguinte`"", 'LAUNCH_TRAY_APP=N')
Conferir-Instalado $seguinte
Conferir-Senha '3-troca-de-versao'

Rodar-Msi '4-versao-antiga-recusada' @('/i', "`"$Msi`"") 1603
Conferir-Instalado $seguinte

Rodar-Msi '5-desinstalacao' @('/x', "`"$MsiSeguinte`"")
Conferir-Removido

Write-Host '== 6-instalacao-pelo-exe'
$p = Start-Process $Exe -ArgumentList '--silent-install' -PassThru
if (-not $p.WaitForExit(300000)) { throw 'O .exe não terminou a instalação em 5 minutos' }
Conferir (Esperar-Servico 'Running') 'serviço em execução'
Conferir ((Entradas).Count -eq 1) 'na lista de programas'

Rodar-Msi '7-msi-sobre-exe' @('/i', "`"$Msi`"", 'LAUNCH_TRAY_APP=N')
Conferir-Instalado $versao

Rodar-Msi '8-desinstalacao-final' @('/x', "`"$Msi`"")
Conferir-Removido
Write-Host 'Instalador aprovado'

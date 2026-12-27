# Gera o MSI a partir da pasta do aplicativo já compilado (RapinaRemoteSupport, na raiz do repositório).
# Trabalha numa cópia de res/msi, porque o preprocess.py altera os arquivos do projeto.
param(
    [Parameter(Mandatory)][string]$Versao,
    [Parameter(Mandatory)][string]$Saida
)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot
$app = 'RapinaRemoteSupport'
$trabalho = Join-Path ([IO.Path]::GetTempPath()) "rapina-msi-$Versao"
if (Test-Path $trabalho) { Remove-Item $trabalho -Recurse -Force }
New-Item -ItemType Directory $trabalho | Out-Null
Copy-Item "$raiz/res/msi" "$trabalho/msi" -Recurse
Copy-Item "$raiz/res/icon.ico" $trabalho

$fonte = $env:RAPINA_CODIGO_FONTE
if (-not $fonte) { $fonte = (Get-Content "$raiz/rapina/config.json" -Raw | ConvertFrom-Json).codigo_fonte }
$arp = @{
    Contact  = @{ msi = 'ARPCONTACT'; v = 'Rapina' }
    HelpLink = @{ msi = 'ARPHELPLINK'; v = $fonte }
    ReadMe   = @{ msi = 'ARPREADME'; v = $fonte }
} | ConvertTo-Json -Compress

Push-Location "$trabalho/msi"
try {
    python preprocess.py -d "$raiz/$app" --app-name $app --display-name 'Rapina Remote Support' `
        -m Rapina -v $Versao --exact-version --custom-arp $arp
    if ($LASTEXITCODE -ne 0) { throw "preprocess.py falhou (código $LASTEXITCODE)" }
    nuget restore msi.sln
    if ($LASTEXITCODE -ne 0) { throw "nuget restore falhou (código $LASTEXITCODE)" }
    msbuild msi.sln -p:Configuration=Release -p:Platform=x64 /p:TargetVersion=Windows10 -v:minimal
    if ($LASTEXITCODE -ne 0) { throw "msbuild falhou (código $LASTEXITCODE)" }
    $msi = @(Get-ChildItem Package/bin -Recurse -Filter *.msi)
    if ($msi.Count -ne 1) { throw "Esperava um MSI, encontrei $($msi.Count)" }
}
finally { Pop-Location }
New-Item -ItemType Directory (Split-Path $Saida) -Force | Out-Null
Copy-Item $msi[0].FullName $Saida
Write-Host "$Saida pronto, versão $Versao"

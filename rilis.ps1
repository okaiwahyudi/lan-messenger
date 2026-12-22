# Membuat rilis baru:
#   powershell -ExecutionPolicy Bypass -File rilis.ps1 0.2.1 "Perbaikan suara telepon"
# Lalu unggah kedua file di folder rilis\<versi> ke GitHub Releases.
param(
  [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Versi,
  [string]$Catatan = "LAN Messenger $Versi"
)
$ErrorActionPreference = 'Stop'
$env:Path += ";$HOME\.cargo\bin"
$kunci = "$HOME\.lan-messenger\update.key"
if (-not (Test-Path $kunci)) { throw "Kunci rahasia tidak ada: $kunci. Salin dari cadangan Anda." }

# Cargo menulis kemajuannya ke stderr. Yang menentukan berhasil atau tidak adalah kode keluarnya.
function Invoke-Step($Gagal, [scriptblock]$Perintah) {
  $ErrorActionPreference = 'Continue'
  & $Perintah
  if ($LASTEXITCODE) { throw $Gagal }
}

Push-Location "$PSScriptRoot\src-tauri"
try {
  # Nomor versi hanya disimpan di Cargo.toml.
  $toml = "$PWD\Cargo.toml"
  $isi = [regex]::Replace([IO.File]::ReadAllText($toml), '(?m)^version = "[^"]*"', "version = `"$Versi`"")
  [IO.File]::WriteAllText($toml, $isi)

  Invoke-Step 'Uji gagal, rilis dibatalkan.' { cargo test }
  $env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($kunci)
  Invoke-Step 'Pembuatan Setup gagal.' { npx --yes '@tauri-apps/cli@2' build --ci }

  $folder = "$PSScriptRoot\rilis\$Versi"
  New-Item -ItemType Directory -Force $folder | Out-Null
  $nama = "LAN-Messenger-Setup-$Versi.exe"
  $asal = "$PWD\target\release\bundle\nsis\LAN Messenger_${Versi}_x64-setup.exe"
  Copy-Item $asal "$folder\$nama" -Force
  $info = @{
    version = $Versi
    notes = $Catatan
    pub_date = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = @{ 'windows-x86_64' = @{
      signature = [IO.File]::ReadAllText("$asal.sig")
      url = "https://github.com/okaiwahyudi/lan-messenger/releases/download/v$Versi/$nama"
    } }
  }
  [IO.File]::WriteAllText("$folder\latest.json", ($info | ConvertTo-Json -Depth 5))
  Write-Host "Selesai. Unggah isi folder ini ke rilis GitHub bertanda v${Versi}: $folder"
} finally {
  $env:TAURI_SIGNING_PRIVATE_KEY = $null
  Pop-Location
}

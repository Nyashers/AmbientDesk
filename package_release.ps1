param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if ($env:USERPROFILE) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path $cargoBin) {
        $env:PATH = "$cargoBin;$env:PATH"
    }
}

# Read APP_NAME, APP_SUBTITLE, APP_VERSION directly from src/settings.rs
$settingsSrc = Get-Content (Join-Path $root 'src\settings.rs') -Raw -Encoding UTF8
$appName = if ($settingsSrc -match 'pub const APP_NAME:\s*&str\s*=\s*"([^"]+)"') { $Matches[1] } else { 'AmbientDesk' }
$appSub  = if ($settingsSrc -match 'pub const APP_SUBTITLE:\s*&str\s*=\s*"([^"]+)"') { $Matches[1] } else { 'Snow Season' }
$appVer  = if ($settingsSrc -match 'pub const APP_VERSION:\s*&str\s*=\s*"([^"]+)"') { $Matches[1] } else { '0.5.1 Beta Ru' }
$safeVer = ($appVer -replace '[^A-Za-z0-9._-]+', '_').Trim('_')

if (-not $SkipBuild) {
    Write-Host "Building release binary ($appName $appVer)..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }
}

$exeSrc = Join-Path $root "target\release\$appName.exe"
if (-not (Test-Path $exeSrc)) {
    throw "Release binary not found: $exeSrc"
}

$distRoot = Join-Path $root 'dist'
$pkgName  = "${appName}_${safeVer}"
$pkgDir   = Join-Path $distRoot $pkgName
$zipPath  = Join-Path $distRoot "$pkgName.zip"

if (Test-Path $pkgDir) { Remove-Item $pkgDir -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
New-Item -ItemType Directory -Path $pkgDir -Force | Out-Null

Copy-Item $exeSrc (Join-Path $pkgDir "$appName.exe") -Force

$portableNote = @"
Наличие этого файла рядом с $appName.exe включает портативный режим:
все настройки и пользовательские пресеты сохраняются в папку ${appName}_Data рядом с программой.

Если удалить этот файл (или запускать один только $appName.exe), настройки будут
храниться в стандартной папке пользователя: %APPDATA%\$appName
"@
[System.IO.File]::WriteAllText((Join-Path $pkgDir 'portable.txt'), $portableNote, [System.Text.UTF8Encoding]::new($false))

$readme = @"
$appName - $appSub ($appVer)
============================================================

Живой зимний GPU-оверлей для рабочего стола Windows:
снег, сугробы на панели задач и окнах, гирлянда, морозное стекло и реакция на звук.

ЗАПУСК
------
1. Распакуйте архив в любую папку и запустите $appName.exe.
2. При первом запуске Windows SmartScreen может показать предупреждение
   для неподписанного файла: нажмите "Подробнее" -> "Выполнить в любом случае".
3. Закрытие окна настроек (крестик) сворачивает программу в трей рядом с часами -
   эффекты продолжают работать. Полный выход: через значок в трее или кнопку
   "Выход" на вкладке "Система".

ПОРТАТИВНЫЙ РЕЖИМ
-----------------
- Пока рядом с $appName.exe лежит файл portable.txt, все настройки и пресеты
  сохраняются в папку ${appName}_Data внутри этой папки (программу можно переносить
  целиком на флешке или удалить одной папкой).
- Если перенести один только $appName.exe (без portable.txt), настройки будут
  храниться в %APPDATA%\$appName.

СИСТЕМНЫЕ ТРЕБОВАНИЯ
--------------------
- ОС: Windows 10 (64-bit, версия 2004 / build 19041+) или Windows 11 (64-bit)
- Видеокарта: любая с поддержкой DirectX 12 (Feature Level 11_0, WDDM 2.0+) -
  подходят дискретные NVIDIA / AMD и встроенные Intel HD 520+ / Iris Xe / AMD Vega+
- ОЗУ: от 4 ГБ (приложение потребляет ~80-200 МБ), видеопамять: от 512 МБ
- Дополнительных библиотек (VC++ Redistributable и т.п.) не требуется.

ПОЛЕЗНЫЕ ПОДСКАЗКИ
------------------
- Полноэкранные игры автоматически ставят оверлей на паузу.
- Свои настройки сцены можно сохранять и делиться ими в JSON ("Система -> Мои пресеты").
- Для записи экрана / OBS: "Система -> Производительность и захват экрана".
- На слабых ноутбуках со встроенной графикой выберите качество "Эконом 1/4"
  или "Баланс 1/2" на вкладке "Система".
"@
[System.IO.File]::WriteAllText((Join-Path $pkgDir 'README.txt'), $readme, [System.Text.UTF8Encoding]::new($false))

Compress-Archive -Path (Join-Path $pkgDir '*') -DestinationPath $zipPath -CompressionLevel Optimal -Force

$exeHash = (Get-FileHash (Join-Path $pkgDir "$appName.exe") -Algorithm SHA256).Hash
$zipHash = (Get-FileHash $zipPath -Algorithm SHA256).Hash
$exeMb   = [math]::Round((Get-Item (Join-Path $pkgDir "$appName.exe")).Length / 1MB, 2)
$zipMb   = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)

Write-Host ""
Write-Host "Release package ready!" -ForegroundColor Green
Write-Host "  Folder : $pkgDir"
Write-Host "  Archive: $zipPath ($zipMb MB)"
Write-Host "  Binary : $appName.exe ($exeMb MB)"
Write-Host "  SHA256 (exe): $exeHash"
Write-Host "  SHA256 (zip): $zipHash"

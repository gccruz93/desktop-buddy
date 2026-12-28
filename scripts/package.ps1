# Gera dist/desktop-buddy-<versão>-windows-x64.zip: exe (release), buddies/,
# config.json, README, LICENSE e as licenças das dependências.
#   powershell -ExecutionPolicy Bypass -File scripts/package.ps1
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot -Parent
$target = 'x86_64-pc-windows-msvc'
# O cargo lê o .cargo/config.toml (CRT estático) a partir da pasta atual.
Push-Location $root
try {
    cargo build --release --locked --target $target
    if ($LASTEXITCODE) { throw 'cargo build falhou' }

    $json = cargo metadata --format-version 1 --locked --filter-platform $target
    if ($LASTEXITCODE) { throw 'cargo metadata falhou' }
    $meta = $json | ConvertFrom-Json

    $packages = @{}
    $meta.packages | ForEach-Object { $packages[$_.id] = $_ }
    $nodes = @{}
    $meta.resolve.nodes | ForEach-Object { $nodes[$_.id] = $_ }
    $app = $packages[$meta.resolve.root]

    # Só o que é ligado ao exe: dependências normais, sem build, dev e proc-macros.
    $used = @{}
    $queue = New-Object System.Collections.Queue
    $queue.Enqueue($app.id)
    while ($queue.Count) {
        foreach ($dep in $nodes[$queue.Dequeue()].deps) {
            $normal = $dep.dep_kinds | Where-Object { -not $_.kind }
            $macro = $packages[$dep.pkg].targets | Where-Object { $_.kind -contains 'proc-macro' }
            if ($normal -and -not $macro -and -not $used[$dep.pkg]) {
                $used[$dep.pkg] = $true
                $queue.Enqueue($dep.pkg)
            }
        }
    }

    # Textos iguais aparecem uma vez só, com a lista de quem os usa.
    $texts = [ordered]@{}
    function Add-License($text, $owner) {
        $key = $text.Replace("`r", '').Trim()
        if (-not $texts.Contains($key)) { $texts[$key] = New-Object System.Collections.Generic.List[string] }
        $texts[$key].Add($owner)
    }

    $index = @()
    $withoutFile = @()
    $apache = $null
    # Sem `source` são os crates deste projeto (buddy-core): vale o LICENSE da raiz.
    foreach ($crate in ($used.Keys | ForEach-Object { $packages[$_] } | Where-Object source | Sort-Object name, version)) {
        $id = "$($crate.name) $($crate.version)"
        $index += "$id - $($crate.license) - $($crate.repository)"
        $files = @(Get-ChildItem (Split-Path $crate.manifest_path) -File |
            Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)' -and $_.Extension -ne '.spdx' } |
            Sort-Object Name)
        if (-not $files) { $withoutFile += $crate }
        foreach ($file in $files) {
            $text = [IO.File]::ReadAllText($file.FullName)
            Add-License $text "$id ($($file.Name))"
            if (-not $apache -and $text -match 'Apache License' -and $text -match 'TERMS AND CONDITIONS') { $apache = $text }
        }
    }
    if (-not $apache) { throw 'texto da Apache-2.0 não encontrado' }
    # Crates publicados sem arquivo de licença: vale o texto padrão da Apache-2.0.
    foreach ($crate in $withoutFile) {
        if ($crate.license -notmatch 'Apache-2\.0') {
            throw "$($crate.name) não tem arquivo de licença ($($crate.license)); trate no scripts/package.ps1"
        }
        Add-License $apache "$($crate.name) $($crate.version) (Apache-2.0)"
    }
    # A biblioteca padrão do Rust também vai dentro do exe.
    Add-License $apache 'Rust standard library (Apache-2.0)'
    $index += 'Rust standard library - MIT OR Apache-2.0 - https://github.com/rust-lang/rust'

    $notices = @('Licenças das dependências incluídas no desktop-buddy.exe', '') + $index
    foreach ($entry in $texts.GetEnumerator()) {
        $notices += '', ('=' * 78)
        $notices += $entry.Value
        $notices += ('=' * 78), '', $entry.Key
    }

    $name = "desktop-buddy-$($app.version)-windows-x64"
    $dist = Join-Path $root 'dist'
    $stage = Join-Path $dist $name
    $zip = "$stage.zip"
    foreach ($old in $stage, $zip) {
        if (Test-Path $old) { Remove-Item $old -Recurse -Force }
    }
    New-Item -ItemType Directory $stage | Out-Null

    Copy-Item (Join-Path $meta.target_directory "$target\release\desktop-buddy.exe") $stage
    Copy-Item buddies -Destination $stage -Recurse
    Copy-Item config.json, README.md, LICENSE $stage
    [IO.File]::WriteAllText((Join-Path $stage 'THIRD-PARTY-LICENSES.txt'),
        ($notices -join "`r`n"), (New-Object Text.UTF8Encoding $true))
    # Avisos detalhados da biblioteca padrão, quando a toolchain os traz.
    $std = Join-Path (rustc --print sysroot) 'share\doc\rust\COPYRIGHT-library.html'
    if (Test-Path $std) { Copy-Item $std (Join-Path $stage 'THIRD-PARTY-RUST-STD.html') }

    # O tar do Windows grava caminhos com "/" no zip (o Compress-Archive do PowerShell 5.1, não).
    & "$env:SystemRoot\System32\tar.exe" -a -cf $zip -C $dist $name
    if ($LASTEXITCODE) { throw 'falha ao criar o zip' }
    Write-Host "Pacote gerado: $zip"
}
finally {
    Pop-Location
}

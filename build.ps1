# Compile, test, clean, and launch GitCthulhu.
#
#   .\build.ps1              debug build of the app
#   .\build.ps1 debug        same as the default
#   .\build.ps1 release      optimised build
#   .\build.ps1 run          open the debug app; anything after -- is passed to it
#   .\build.ps1 test         workspace tests; anything after -- is passed to cargo test
#   .\build.ps1 check        type-check without writing a binary
#   .\build.ps1 clean        delete target\
#   .\build.ps1 tools        show rustc, cargo, rustup, and git
#   .\build.ps1 version      show the program's version; with X.Y.Z after it, change it
#
# The debug binary is target\debug\git_cthulhu.exe.
# The release binary is target\release\git_cthulhu.exe.
# debug and release also build the Diff, Outgoing and merge windows (resolver\, needs dotnet).

[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('debug', 'release', 'run', 'test', 'check', 'clean', 'tools', 'version')]
    [string]$Task = 'debug',

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Rest = @()
)

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Add-CargoToPath {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    $cargoExe = Join-Path $cargoBin 'cargo.exe'
    if ((Test-Path $cargoExe) -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:Path = "$cargoBin;$env:Path"
    }
}

function Require-Cargo {
    Add-CargoToPath
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw @"
cargo is not on PATH.
Install Rust from https://rustup.rs, then open a new PowerShell window.
On Windows the default toolchain also needs the Visual Studio C++ build tools
(the linker link.exe). rustup's installer can install those for you.
"@
    }
}

function Invoke-Cargo {
    param([Parameter(Mandatory = $true)][string[]]$Arguments)
    if ($Rest.Count -gt 0) {
        $Arguments = $Arguments + $Rest
    }
    Write-Host "cargo $($Arguments -join ' ')"
    & cargo @Arguments
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}

# The Diff, Outgoing and merge windows are a .NET program of their own (resolver\), which GitCthulhu
# starts from where this builds it. Built here so that a build of the app never leaves old windows
# beside it.
function Build-Windows {
    if (-not (Get-Command dotnet -ErrorAction SilentlyContinue)) {
        Write-Warning 'dotnet is not on PATH: the Diff, Outgoing and merge windows were not built.'
        return
    }
    $project = Join-Path $PSScriptRoot 'resolver\src\Resolve.App'
    Write-Host "dotnet build $project -c Release"
    & dotnet build $project -c Release --nologo -v q
    if ($LASTEXITCODE -ne 0) {
        throw 'The Diff, Outgoing and merge windows did not build. Close any that are open (and GitCthulhu), then run this again.'
    }
}

# The program's one version, in Cargo.toml's [workspace.package].
$VersionLine = '(?<=\[workspace\.package\]\s+version = ")[^"]+'

function Get-AppVersion {
    [regex]::Match((Get-Content Cargo.toml -Raw), $VersionLine).Value
}

function Set-AppVersion {
    param([Parameter(Mandatory = $true)][string]$New)
    # Semver's own form: no leading zeros, and an optional pre-release such as 1.0.0-beta.1.
    $number = '(0|[1-9][0-9]*)'
    if ($New -notmatch "^$number\.$number\.$number(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$") {
        throw "'$New' is not a version. Use X.Y.Z, such as 0.2.0."
    }
    $file = Join-Path $PSScriptRoot 'Cargo.toml'
    $text = [regex]::Replace([IO.File]::ReadAllText($file), $VersionLine, $New)
    [IO.File]::WriteAllText($file, $text)
    # Cargo.lock names each member's version, and a --locked build refuses one that is behind.
    & cargo update --workspace --offline --quiet
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}

Require-Cargo

switch ($Task) {
    'tools' {
        & rustc --version
        & cargo --version
        & rustup show
        if (Get-Command git -ErrorAction SilentlyContinue) {
            & git --version
        }
        else {
            Write-Warning 'git is not on PATH. Fetch, push, pull, stash, and branch commands need it.'
        }
    }
    'check' {
        Invoke-Cargo @('check', '--workspace')
    }
    'debug' {
        Build-Windows
        Invoke-Cargo @('build', '-p', 'app', '--bin', 'git_cthulhu')
        Write-Host "Debug binary: $(Join-Path $PSScriptRoot 'target\debug\git_cthulhu.exe')"
    }
    'release' {
        Build-Windows
        Invoke-Cargo @('build', '-p', 'app', '--bin', 'git_cthulhu', '--release')
        Write-Host "GitCthulhu $(Get-AppVersion)"
        Write-Host "Release binary: $(Join-Path $PSScriptRoot 'target\release\git_cthulhu.exe')"
    }
    'run' {
        Invoke-Cargo @('run', '-p', 'app', '--bin', 'git_cthulhu', '--')
    }
    'test' {
        if ($Rest.Count -gt 0) {
            Invoke-Cargo @('test')
        }
        else {
            Invoke-Cargo @('test', '--workspace')
        }
    }
    'version' {
        if ($Rest.Count -gt 0) {
            Set-AppVersion $Rest[0]
            Write-Host "Commit Cargo.toml and Cargo.lock, then tag the release: git tag v$(Get-AppVersion)"
        }
        Write-Host "GitCthulhu $(Get-AppVersion)"
    }
    'clean' {
        Invoke-Cargo @('clean')
    }
}

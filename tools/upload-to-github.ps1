# Upload to GitHub: puts this project on GitHub the first time, and sends your changes after.
# Start it with "Upload to GitHub.cmd" in the project folder (double-click).
#
# Needs Git for Windows; if it is missing, the script offers to install it with winget.
# With GitHub CLI (gh) installed, the script creates the repository for you. Without it,
# you create an empty repository on github.com and paste its address here. On the first
# upload, Git or gh asks you to sign in to GitHub in the browser.
#
# Written for Windows PowerShell 5.1 (part of Windows) and PowerShell 7.

$Root = Split-Path -Parent $PSScriptRoot
$DefaultName = 'victus-pointer-guard'
$Description = 'Victus Control Center: screen-off guard, CPU profiles and thermal engine for the HP Victus 16 (Rust, Windows)'

function Say([string]$Text, [string]$Color = 'Gray') {
    Write-Host $Text -ForegroundColor $Color
}

function Stop-Upload([string]$Text) {
    Say ''
    Say $Text 'Red'
    exit 1
}

# One answer typed by you. Without a console to type in, the script stops (rather than
# asking forever).
function Read-Answer([string]$Prompt) {
    try {
        $answer = Read-Host $Prompt
    } catch {
        Stop-Upload 'This script needs your answers: start it with "Upload to GitHub.cmd".'
    }
    if ($null -eq $answer) { Stop-Upload 'No answer could be read: start it with "Upload to GitHub.cmd".' }
    return $answer.Trim()
}

# A question with a default answer (Enter keeps it).
function Ask([string]$Question, [string]$Default = '') {
    $prompt = $Question
    if ($Default) { $prompt = "$Question [$Default]" }
    $answer = Read-Answer $prompt
    if (-not $answer) { return $Default }
    return $answer
}

function Confirm-Choice([string]$Question, [bool]$Default) {
    if ($Default) { $hint = 'Y/n' } else { $hint = 'y/N' }
    while ($true) {
        $answer = Read-Answer "$Question ($hint)"
        if (-not $answer) { return $Default }
        $a = $answer.ToLowerInvariant()
        if ($a -eq 'y' -or $a -eq 'yes') { return $true }
        if ($a -eq 'n' -or $a -eq 'no') { return $false }
        Say 'Please answer y or n.' 'Yellow'
    }
}

# Runs git, shows its output, and says whether it worked.
function Invoke-Git {
    & git @args | Out-Host
    return ($LASTEXITCODE -eq 0)
}

function Open-Page([string]$Url) {
    if ($env:OS -eq 'Windows_NT') {
        Start-Process $Url
    } else {
        Say "Open this page: $Url"
    }
}

# The repository's page, from its git address.
function Get-WebUrl([string]$Remote) {
    $url = $Remote.Trim()
    if ($url -match '^git@github\.com:(.+)$') { $url = 'https://github.com/' + $Matches[1] }
    if ($url.EndsWith('.git')) { $url = $url.Substring(0, $url.Length - 4) }
    return $url
}

# With GitHub CLI: sign in if needed, then create the repository and connect it as origin.
function New-RepoWithGh {
    & gh auth status > $null 2> $null
    if ($LASTEXITCODE -ne 0) {
        Say 'Sign in to GitHub: gh shows a one-time code and opens the browser.' 'Yellow'
        & gh auth login --hostname github.com --git-protocol https --web
        if ($LASTEXITCODE -ne 0) { Stop-Upload 'GitHub sign-in did not finish. Run this again to retry.' }
    }
    while ($true) {
        $name = Ask 'Repository name' $DefaultName
        if ($name -notmatch '^[A-Za-z0-9._-]+$') {
            Say 'Use letters, digits, dots, dashes and underscores only.' 'Yellow'
            continue
        }
        $public = Confirm-Choice 'Make it public (anyone can see the code)?' $false
        if ($public) { $visibility = '--public' } else { $visibility = '--private' }
        & gh repo create $name $visibility --description $Description --source $Root --remote origin
        if ($LASTEXITCODE -eq 0) { return }
        & git remote remove origin > $null 2> $null
        Say 'GitHub did not create it (you may already have a repository with that name). Try another name.' 'Yellow'
    }
}

# Without GitHub CLI: you create an empty repository on github.com and paste its address.
function Connect-EmptyRepo {
    Say 'Create an EMPTY repository on GitHub:' 'Yellow'
    Say "  1. In the page that opens, type a name (for example $DefaultName) and choose Private or Public."
    Say '  2. Leave "Add a README", .gitignore and license off, then click "Create repository".'
    Say '  3. Copy the address GitHub shows (https://github.com/you/name.git) and paste it here.'
    Open-Page 'https://github.com/new'
    while ($true) {
        $url = (Ask 'Repository address').TrimEnd('/')
        if (-not $url) { continue }
        if ($url -match '^https://github\.com/[^/\s]+/[^/\s]+$' -or $url -match '^git@github\.com:[^/\s]+/[^/\s]+$') { break }
        if (Confirm-Choice 'That does not look like a GitHub address. Use it anyway?' $false) { break }
    }
    if (-not (Invoke-Git remote add origin $url)) { Stop-Upload 'The address could not be added (git remote add).' }
}

Set-Location -LiteralPath $Root
Say 'Upload to GitHub' 'Cyan'
Say "Folder: $Root"
Say ''

# 1. Git
if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Say 'Git is not installed.' 'Yellow'
    if ((Get-Command winget -ErrorAction SilentlyContinue) -and (Confirm-Choice 'Install Git for Windows now (winget)?' $true)) {
        & winget install --id Git.Git --exact --source winget --accept-package-agreements --accept-source-agreements
        $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    }
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        Open-Page 'https://git-scm.com/download/win'
        Stop-Upload 'Install Git for Windows from https://git-scm.com/download/win, then run this again.'
    }
}

# 2. The version, for the commit message
$Version = ''
$cargo = Join-Path $Root 'Cargo.toml'
if (Test-Path -LiteralPath $cargo) {
    $m = Select-String -LiteralPath $cargo -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if ($m) { $Version = $m.Matches[0].Groups[1].Value }
}

# 3. The local repository (branch main)
$IsNew = -not (Test-Path -LiteralPath (Join-Path $Root '.git'))
if ($IsNew) {
    if (-not (Invoke-Git init --quiet)) { Stop-Upload 'git init failed.' }
    & git symbolic-ref HEAD refs/heads/main
}
& git rev-parse --is-inside-work-tree > $null 2> $null
if ($LASTEXITCODE -ne 0) {
    # Git refuses a folder it thinks belongs to someone else (on an external drive, say).
    & git config --global --add safe.directory ($Root -replace '\\', '/')
    & git rev-parse --is-inside-work-tree > $null 2> $null
    if ($LASTEXITCODE -ne 0) { Stop-Upload 'Git cannot use this folder.' }
}

# 4. Who the commits are from (shown publicly on GitHub)
# (Git's answers are made strings: "nothing" from a program is not $null in PowerShell.)
$name = [string](& git config user.name)
$email = [string](& git config user.email)
if ([string]::IsNullOrWhiteSpace($name) -or [string]::IsNullOrWhiteSpace($email)) {
    Say 'Git needs a name and an email for your commits. Both are shown on GitHub.' 'Yellow'
    Say 'To keep your email private, use the address GitHub gives you under Settings > Emails'
    Say '(it looks like 12345678+yourname@users.noreply.github.com).'
    while ([string]::IsNullOrWhiteSpace($name)) { $name = Ask 'Your name' }
    while ($email -notmatch '^[^@\s]+@[^@\s]+\.[^@\s]+$') { $email = Ask 'Your email' }
    & git config --global user.name $name
    & git config --global user.email $email
}

# 5. Commit what changed
if (-not (Invoke-Git add --all)) { Stop-Upload 'git add failed.' }
& git rev-parse --verify --quiet HEAD > $null 2> $null
$HasCommits = ($LASTEXITCODE -eq 0)
$changes = [string](& git status --porcelain)
if ($changes) {
    if ($HasCommits) { $default = 'Update' } else { $default = 'Victus Pointer Guard' }
    if ($Version) { if ($HasCommits) { $default = "Update to $Version" } else { $default = "Victus Pointer Guard $Version" } }
    $message = Ask 'Commit message' $default
    if (-not (Invoke-Git commit --quiet -m $message)) { Stop-Upload 'git commit failed.' }
    Say "Saved: $message" 'Green'
} elseif (-not $HasCommits) {
    Stop-Upload 'There is nothing to upload in this folder.'
} else {
    Say 'No changes since the last upload.'
}

# 6. Where it goes
$remote = [string](& git remote get-url origin 2> $null)
if ($LASTEXITCODE -ne 0 -or -not $remote) {
    if (Get-Command gh -ErrorAction SilentlyContinue) { New-RepoWithGh } else { Connect-EmptyRepo }
    $remote = [string](& git remote get-url origin)
}

# 7. Upload
$branch = ([string](& git rev-parse --abbrev-ref HEAD)).Trim()
Say ''
Say "Uploading to $remote ..." 'Cyan'
Say '(The first time, sign in to GitHub in the window that opens.)'
if (-not (Invoke-Git push -u origin $branch)) {
    Say ''
    Say 'The upload did not go through.' 'Red'
    Say 'If GitHub says the repository is not empty, it was created with a README or license.'
    Say 'Create a new, empty repository, then run this in the folder:'
    Say '  git remote set-url origin <the new address>'
    Say 'and run Upload to GitHub again.'
    exit 1
}

$web = Get-WebUrl $remote
Say ''
Say "Done: $web" 'Green'
if (Confirm-Choice 'Open it in the browser?' $true) { Open-Page $web }

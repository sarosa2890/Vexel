param([switch]$Initialize)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
$vault=Join-Path $env:LOCALAPPDATA 'VexelSigning'
$key=Join-Path $vault 'release.dpapi'
$pub=Join-Path $PSScriptRoot 'update.pub'
$crypto=[Security.Cryptography.ProtectedData]
$scope=[Security.Cryptography.DataProtectionScope]::CurrentUser
if ($Initialize) {
    if ((Test-Path $pub) -or (Test-Path $key)) { throw 'Signing identity already exists' }
    New-Item -ItemType Directory -Force $vault | Out-Null
    $pair=node -e 'const c=require("crypto"),p=c.generateKeyPairSync("ed25519");console.log(p.privateKey.export({format:"der",type:"pkcs8"}).toString("base64"));console.log(p.publicKey.export({format:"der",type:"spki"}).subarray(-32).toString("hex"))'
    if ($LASTEXITCODE -or $pair.Count -ne 2) {throw 'Key generation failed'}
    [IO.File]::WriteAllBytes($key,$crypto::Protect([Convert]::FromBase64String($pair[0]),$null,$scope))
    [IO.File]::WriteAllText($pub,$pair[1])
    return
}
$secret=$crypto::Unprotect([IO.File]::ReadAllBytes($key),$null,$scope)
$version=(Get-Item "$root/target/package/app/Vexel.exe").VersionInfo.ProductVersion
$zip="Vexel-$version-Portable-x64.zip"
$setup="Vexel-$version-Setup-x64.exe"
$sha=(Get-FileHash "$root/dist/$zip").Hash.ToLowerInvariant()
$installer=(Get-FileHash "$root/dist/$setup").Hash.ToLowerInvariant()
$payload="Vexel-win64-v1|$version|$sha|$installer"
$signature=[Convert]::ToBase64String($secret) | node -e 'const c=require("crypto"),k=c.createPrivateKey({key:Buffer.from(require("fs").readFileSync(0,"utf8").trim(),"base64"),format:"der",type:"pkcs8"});if(c.createPublicKey(k).export({format:"der",type:"spki"}).subarray(-32).toString("hex")!==process.argv[2])process.exit(1);console.log(c.sign(null,Buffer.from(process.argv[1]),k).toString("hex"))' $payload ([IO.File]::ReadAllText($pub).Trim())
if($LASTEXITCODE -or $signature.Length -ne 128){throw 'Signing failed'}
@{version=$version;zip=$sha;setup=$installer;signature=$signature} | ConvertTo-Json -Compress | Set-Content "$root/dist/update.json" -Encoding ascii

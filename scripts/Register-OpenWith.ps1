# Offer Kitclip in Explorer without replacing the user's default player.
[CmdletBinding(SupportsShouldProcess)]
param([string]$Executable = (Join-Path $env:LOCALAPPDATA 'Programs\Kitclip\Kitclip.exe'))

$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath $Executable
if ($exe.PSIsContainer -or $exe.Name -ne 'Kitclip.exe') { throw 'Select Kitclip.exe.' }
$command = '"{0}" "%1"' -f $exe.FullName
$icon = '"{0}",0' -f $exe.FullName
$types = '.mp4','.mov','.mkv','.webm','.avi','.m4v','.mpg','.mpeg','.ts','.mts','.m2ts','.wmv','.flv','.3gp','.ogv'
$classes = 'Software\Classes'
$program = 'Kitclip.Video'
$app = 'Applications\Kitclip.exe'
$hkcu = [Microsoft.Win32.Registry]::CurrentUser
foreach ($name in $program,$app) {
    $key = $hkcu.OpenSubKey("$classes\$name\shell\open\command")
    if ($key) {
        try {
            if ($key.GetValue('') -ne $command) {
                throw "Another installation owns $name. Its registration was left unchanged."
            }
        } finally { $key.Dispose() }
    }
}
if (!$PSCmdlet.ShouldProcess($exe.FullName, "Offer Kitclip in Open with for $($types.Count) video extensions for this user")) { return }

function Set-KitclipRegistration([string]$Path,[string]$Name,[string]$Value) {
    $key = $hkcu.CreateSubKey("$classes\$Path")
    try { $key.SetValue($Name,$Value,[Microsoft.Win32.RegistryValueKind]::String) }
    finally { $key.Dispose() }
}
Set-KitclipRegistration $program '' 'Kitclip video'
Set-KitclipRegistration "$program\Application" 'ApplicationName' 'Kitclip'
Set-KitclipRegistration $app 'FriendlyAppName' 'Kitclip'
foreach ($name in $program,$app) {
    Set-KitclipRegistration "$name\DefaultIcon" '' $icon
    Set-KitclipRegistration "$name\shell\open" 'MultiSelectModel' 'Single'
    Set-KitclipRegistration "$name\shell\open\command" '' $command
}
foreach ($ext in $types) {
    Set-KitclipRegistration "$app\SupportedTypes" $ext ''
    Set-KitclipRegistration "$ext\OpenWithProgids" $program ''
}
if (-not ('Kitclip.Associations' -as [type])) {
    Add-Type -Namespace Kitclip -Name Associations -MemberDefinition '[System.Runtime.InteropServices.DllImport("shell32.dll")] public static extern void SHChangeNotify(int eventId, uint flags, System.IntPtr item1, System.IntPtr item2);'
}
[Kitclip.Associations]::SHChangeNotify(0x08000000,0,[IntPtr]::Zero,[IntPtr]::Zero)
Write-Output "Kitclip registered for $($types.Count) video extensions."

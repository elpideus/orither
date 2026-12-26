# The far end of tools/testbed/cable.py inside the Windows test machine, so that Orither's own adb
# server there holds the phone, as it does on a real PC. Plug and pull the cable with cable.py on
# Linux, as ever. Start it hidden in the machine, before or after Orither:
#
#   powershell -ExecutionPolicy Bypass -File vmcable.ps1 -Usb <folder> [-Port <cable.py's port + 1>]
#
# It carries 127.0.0.1:<port> to cable.py's (10.0.2.2 is Linux's loopback), writes what Windows would
# list of the phone into <folder>, which a test-usb build reads through ORITHER_TEST_USB, and tells
# adb's server of the phone while the cable is in and the phone offers debugging.
param([Parameter(Mandatory)][string]$Usb, [int]$Port = 5665, [string]$Far = '10.0.2.2', [int]$Adb = 5037,
  [string]$Name = 'sdk_gphone64_x86_64')
$ErrorActionPreference = 'Stop'
$serial = "emulator-$($Port - 1)"

function Say($words) { "{0:HH:mm:ss.fff} $words" -f (Get-Date) }

function Connect($to, $at) {
  $c = New-Object Net.Sockets.TcpClient
  try { if ($c.ConnectAsync($to, $at).Wait(1000)) { return $c } } catch { }
  $c.Close()
}

# Sends `words` to adb's server. With -Read, returns what it answers. Nothing where no server runs.
function Ask($words, [switch]$Read) {
  $c = Connect '127.0.0.1' $Adb
  if (-not $c) { return }
  try {
    $stream = $c.GetStream()
    $stream.ReadTimeout = 2000
    $bytes = [Text.Encoding]::ASCII.GetBytes(('{0:x4}{1}' -f $words.Length, $words))
    $stream.Write($bytes, 0, $bytes.Length)
    if ($Read) { (New-Object IO.StreamReader($stream)).ReadToEnd() } else { Start-Sleep -Milliseconds 200 }
  } catch { } finally { $c.Close() }
}

# out: nothing listens at cable.py. in: it does, and the phone offers no debugging. adb: adbd greets.
function Look {
  $c = Connect $Far $Port
  if (-not $c) { return 'out' }
  try {
    $stream = $c.GetStream()
    $stream.ReadTimeout = 1500
    $banner = [Text.Encoding]::ASCII.GetBytes('host::features=shell_v2')
    $sum = 0
    foreach ($byte in $banner) { $sum += $byte }
    $greeting = New-Object IO.MemoryStream
    $writer = New-Object IO.BinaryWriter($greeting)
    # CNXN, the protocol's version, the largest payload, this one's length and sum, CNXN inverted.
    foreach ($word in 1314410051, 16777217, 1048576, $banner.Length, $sum, 2980557244) { $writer.Write([uint32]$word) }
    $writer.Write($banner)
    $all = $greeting.ToArray()
    $stream.Write($all, 0, $all.Length)
    $four = New-Object byte[] 4
    $got = $stream.Read($four, 0, 4)
    if ($got -eq 4 -and 'AUTH', 'CNXN', 'STLS' -contains [Text.Encoding]::ASCII.GetString($four)) { 'adb' } else { 'in' }
  } catch { 'in' } finally { $c.Close() }
}

function Put($folder, $files) {
  $new = "$Usb-new"
  Remove-Item -Recurse -Force $new -ErrorAction SilentlyContinue
  New-Item -ItemType Directory $new | Out-Null
  foreach ($file in $files.Keys) { [IO.File]::WriteAllText("$new\$file", $files[$file] + "`n") }
  Move-Item $new "$Usb\$folder"
}

# What Windows would list: the phone's pictures part, and adb's once it offers debugging. NTFS takes
# no ':' in a name, so a test-usb build reads ';' for it.
function Show($state) {
  Get-ChildItem $Usb | Remove-Item -Recurse -Force
  if ($state -eq 'out') { return }
  Put '1-9;1.0' @{ bInterfaceClass = 'ff'; bInterfaceSubClass = 'ff'; bInterfaceProtocol = '00'; interface = 'MTP' }
  if ($state -eq 'adb') {
    Put '1-9;1.1' @{ bInterfaceClass = 'ff'; bInterfaceSubClass = '42'; bInterfaceProtocol = '01'; interface = 'ADB Interface' }
  }
  Put '1-9' @{ idVendor = '18d1'; idProduct = '4ee7'; manufacturer = 'Google'; product = $Name; serial = $serial }
}

New-Item -ItemType Directory -Force $Usb | Out-Null
Show 'out'
# Open only while the cable is in: adb keeps trying a phone it lost, and would list it again.
$listener = $null
Say "carrying $Port to $Far, adb's server on $Adb"
$carried = New-Object Collections.ArrayList
$shown = 'out'
$looked = [DateTime]::MinValue
while ($true) {
  while ($listener -and $listener.Pending()) {
    $near = $listener.AcceptTcpClient()
    $there = Connect $Far $Port
    if (-not $there) { $near.Close(); continue }
    [void]$carried.Add(@{ near = $near; far = $there
        a = $near.GetStream().CopyToAsync($there.GetStream()); b = $there.GetStream().CopyToAsync($near.GetStream()) })
  }
  foreach ($one in @($carried)) {
    if ($one.a.IsCompleted -or $one.b.IsCompleted) {
      $one.near.Close()
      $one.far.Close()
      $carried.Remove($one)
      Say 'a connection ended'
    }
  }
  if (((Get-Date) - $looked).TotalMilliseconds -ge 500) {
    $known = (Ask 'host:devices' -Read) -match "$serial`t(device|unauthorized)"
    # A phone adb holds is not greeted again.
    $state = if ($known) { 'adb' } else { Look }
    if ($state -ne $shown) {
      Show $state
      Say "cable: $state"
      $shown = $state
    }
    if ($state -eq 'out' -and $listener) { $listener.Stop(); $listener = $null }
    if ($state -ne 'out' -and -not $listener) {
      $listener = New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback, $Port)
      $listener.Start()
    }
    if ($state -eq 'adb' -and -not $known) { Ask "host:emulator:$Port" }
    $looked = Get-Date
  }
  Start-Sleep -Milliseconds 20
}

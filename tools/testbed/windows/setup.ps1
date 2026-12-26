# The test machine's first logon, run elevated by autounattend.xml from the drive with the answer
# file: what a test needs that Windows Setup cannot say, then a restart into an ordinary session.
$media = Split-Path -Parent $MyInvocation.MyCommand.Path

# The agent starts with whoever logs on, not elevated, as a person's programs do.
New-Item -ItemType Directory -Force C:\agent | Out-Null
Copy-Item "$media\agent.ps1" C:\agent\
Copy-Item "$media\agent.vbs" "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\StartUp\orither-agent.vbs"

# A second account, whose name has a space and a letter outside ASCII, as many people's do, for paths
# to get right (Windows Setup refuses such a name in the answer file).
$name = "Zo$([char]0x00EB) Rossi"
New-LocalUser -Name $name -Password (ConvertTo-SecureString "orither-test" -AsPlainText -Force) -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -Group Administrators -Member $name

# It never sleeps by itself, and its power button shuts it down (vm.sh stop).
powercfg /change monitor-timeout-ac 0
powercfg /change standby-timeout-ac 0
powercfg /setacvalueindex SCHEME_CURRENT SUB_BUTTONS PBUTTONACTION 3
powercfg /setactive SCHEME_CURRENT
# Shutting down shuts down: with Fast Startup it hibernates the system, which can hang in QEMU when
# the machine comes back.
reg add "HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power" /v HiberbootEnabled /t REG_DWORD /d 0 /f

# Nothing in this machine may reach WhatsApp: Orither's WhatsApp is only ever tried with its stand-in.
$hosts = "$env:windir\System32\drivers\etc\hosts"
"whatsapp.com", "www.whatsapp.com", "web.whatsapp.com", "api.whatsapp.com", "graph.whatsapp.com",
"whatsapp.net", "static.whatsapp.net", "g.whatsapp.net", "v.whatsapp.net", "mmg.whatsapp.net",
"pps.whatsapp.net", "media.whatsapp.net", "dit.whatsapp.net", "crashlogs.whatsapp.net", "wa.me" |
  ForEach-Object { "0.0.0.0 $_"; ":: $_" } | Add-Content $hosts -Encoding Ascii

# No update restarting it in the middle of a test, and no welcome pages for a new account or Edge.
reg add HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU /v NoAutoUpdate /t REG_DWORD /d 1 /f
reg add HKLM\SOFTWARE\Policies\Microsoft\Windows\OOBE /v DisablePrivacyExperience /t REG_DWORD /d 1 /f
reg add HKLM\SOFTWARE\Policies\Microsoft\Edge /v HideFirstRunExperience /t REG_DWORD /d 1 /f

shutdown /r /t 10

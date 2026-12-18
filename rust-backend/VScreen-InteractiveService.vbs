Option Explicit
Dim sh, fso, base, executable, script, command
Set sh = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
base = fso.GetParentFolderName(WScript.ScriptFullName)
executable = fso.BuildPath(sh.ExpandEnvironmentStrings("%ProgramW6432%"), "PowerShell\7\pwsh.exe")
script = fso.BuildPath(base, "VScreen-InteractiveService.ps1")
If Not fso.FileExists(executable) Then WScript.Quit 2
If Not fso.FileExists(script) Then WScript.Quit 3
command = Chr(34) & executable & Chr(34) & " -NoProfile -NonInteractive -File " & Chr(34) & script & Chr(34)
WScript.Quit sh.Run(command, 0, True)

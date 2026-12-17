' Lanza actualizar-spotifast.ps1 sin abrir ninguna ventana.
Set fso = CreateObject("Scripting.FileSystemObject")
dir = fso.GetParentFolderName(WScript.ScriptFullName)
cmd = "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File """ & dir & "\actualizar-spotifast.ps1"""
CreateObject("WScript.Shell").Run cmd, 0, False

# Fills in a Save dialog of the given process, as a person would: the file name, then Save.
#   powershell -File save-dialog.ps1 <process id> <full path>
# The dialog belongs to the app's window. Its file name box and Save button are plain Windows
# controls, so they get the text and the click as window messages.
param([int]$ProcessId, [string]$Path)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace E2E -Name Win -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, string l);
[DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
'@
$A = [System.Windows.Automation.AutomationElement]
$C = [System.Windows.Automation.PropertyCondition]
$Scope = [System.Windows.Automation.TreeScope]
$end = (Get-Date).AddSeconds(15)
$dialog = $null
while (-not $dialog -and (Get-Date) -lt $end) {
  $dialog = $A::RootElement.FindAll($Scope::Children, (New-Object $C ($A::ProcessIdProperty, $ProcessId))) |
    ForEach-Object { $_.FindFirst($Scope::Children, (New-Object $C ($A::ClassNameProperty, '#32770'))) } |
    Where-Object { $_ } | Select-Object -First 1
  if (-not $dialog) { Start-Sleep -Milliseconds 200 }
}
if (-not $dialog) { 'no dialog'; exit 1 }
$find = { param($id, $class) $dialog.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.AndCondition(
  (New-Object $C ($A::AutomationIdProperty, $id)), (New-Object $C ($A::ClassNameProperty, $class))))) }
$name = & $find '1001' 'Edit'
$save = & $find '1' 'Button'
if (-not $name -or -not $save) { 'no file name box or Save button'; exit 1 }
[void][E2E.Win]::SendMessage([IntPtr]$name.Current.NativeWindowHandle, 0x000C, [IntPtr]::Zero, $Path)   # WM_SETTEXT
Start-Sleep -Milliseconds 200
[void][E2E.Win]::SendMessage([IntPtr]$save.Current.NativeWindowHandle, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)   # BM_CLICK
'saved'

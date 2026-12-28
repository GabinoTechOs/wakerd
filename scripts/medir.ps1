# Mide RAM y CPU sumando todos los procesos con ese nombre.
# Uso:  .\medir.ps1            (Wakerd)
#       .\medir.ps1 Gitify     (para comparar)
param([string]$Nombre = "wakerd", [int]$Segundos = 30)
$a = Get-Process -Name $Nombre -ErrorAction SilentlyContinue
if (-not $a) { Write-Host "No hay ningun proceso llamado $Nombre"; exit 1 }
$cpu0 = ($a | Measure-Object CPU -Sum).Sum
Start-Sleep -Seconds $Segundos
$b = Get-Process -Name $Nombre
$cpu1 = ($b | Measure-Object CPU -Sum).Sum
[pscustomobject]@{
    Procesos    = @($b).Count
    PrivadaMB   = [math]::Round(($b | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB, 1)
    ResidenteMB = [math]::Round(($b | Measure-Object WorkingSet64 -Sum).Sum / 1MB, 1)
    CpuPct1Core = [math]::Round(100 * ($cpu1 - $cpu0) / $Segundos, 2)
} | Format-List

# Подпись кода (code signing)

Сборки Zapret Nova сейчас **не подписаны**: сертификата подписи кода нет, поэтому
SmartScreen и антивирусы могут предупреждать о «неизвестном издателе». Это ожидаемо и не
означает, что файл вредоносный.

## Как включить подпись

Подпись требует платного сертификата Code Signing (OV/EV) от удостоверяющего центра.
Когда сертификат появится, подпись настраивается без изменения кода приложения:

1. **PFX-сертификат** — положить файл `.pfx` в секреты GitHub, а пароль отдельным секретом:
   - `WINDOWS_CERT_PFX` — содержимое сертификата в base64;
   - `WINDOWS_CERT_PASSWORD` — пароль от `.pfx`.

2. В `.github/workflows/release.yml` перед шагом сборки добавить расшифровку сертификата и
   передать его в переменные окружения, которые понимает Tauri:

   ```yaml
   - name: Import certificate
     shell: pwsh
     run: |
       $pfx = [Convert]::FromBase64String("${{ secrets.WINDOWS_CERT_PFX }}")
       $path = "$env:RUNNER_TEMP\cert.pfx"
       [IO.File]::WriteAllBytes($path, $pfx)
       "TAURI_SIGNING_PRIVATE_KEY=$path" | Out-File -Append $env:GITHUB_ENV
       "TAURI_SIGNING_PRIVATE_KEY_PASSWORD=${{ secrets.WINDOWS_CERT_PASSWORD }}" | Out-File -Append $env:GITHUB_ENV
   ```

   Для Windows-установщика Tauri использует `signtool` через переменные
   `TAURI_WINDOWS_CERTIFICATE_THUMBPRINT`/`TAURI_WINDOWS_TIMESTAMP_URL` (либо
   `azure-trusted-signing`). Достаточно задать отпечаток сертификата, установленного на раннере.

3. После появления подписи убрать из текста релиза и README строку о том, что сборки не
   подписаны.

## Проверка подписи локально

```powershell
Get-AuthenticodeSignature .\Zapret.Nova_0.3.0_x64-setup.exe | Format-List Status, SignerCertificate
```

`Status` должен быть `Valid`. Пока сертификата нет — `NotSigned`, и это нормально.

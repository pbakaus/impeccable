@echo off
setlocal
rem Impeccable launcher (Windows). Runs bin\windows-<arch>\impeccable.exe next
rem to this file, else a cached or freshly downloaded engine binary.
rem
rem Structure notes (this file is exercised by dry parsing and string-level
rem tests, not yet on a real Windows machine):
rem - No multi-line parenthesized blocks: cmd expands %var% at block parse
rem   time, which made the old download path read back empty %url%/%cached%.
rem   Linear goto flow keeps every expansion on its own line, and avoids
rem   delayed expansion eating ! characters in user arguments.
rem - The unversioned user binary and the PATH candidate are validated with
rem   the engine-probe handshake (see :probe) so the retired 3.x npm CLI,
rem   whose bin is also named impeccable, is never exec'd. The sibling binary
rem   must also report the version in VERSION: it is not tracked, so a skill
rem   upgrade can leave an old engine in place. The user binary outlives every
rem   skill upgrade, so it must report that version too. IMPECCABLE_BIN stays
rem   trusted.
rem - Downloads and the version-pinned cache are verified via certutil
rem   against engine-checksums.txt next to this file, and fail closed; a
rem   .verified stamp lets later runs skip hashing the cache while it holds
rem   the manifest digest and the binary's size and is not older than the
rem   binary. On ARM64 the arm64 asset is tried first and the x64 asset is the
rem   fallback (Windows on ARM runs x64 binaries), each only when the manifest
rem   has a line for it.
rem - Nothing is resolved from the working directory, which may be a project
rem   nobody has vetted (#1735). cmd looks there before PATH for every command
rem   run by name unless NoDefaultCurrentDirectoryInExePath is set, and so
rem   does where unless it is given $PATH. The engine runs without the
rem   variable when this launcher set it, so its own child shells behave as
rem   they did.
set "cwd_guard="
if not defined NoDefaultCurrentDirectoryInExePath set "cwd_guard=1"& set "NoDefaultCurrentDirectoryInExePath=1"
if not defined IMPECCABLE_SKILL_DIR set "IMPECCABLE_SKILL_DIR=%~dp0.."
if not defined IMPECCABLE_SELF set "IMPECCABLE_SELF=%~f0"
set "arch=x64"
if /I "%PROCESSOR_ARCHITECTURE%"=="ARM64" set "arch=arm64"

if not defined IMPECCABLE_BIN goto no_env_bin
if not exist "%IMPECCABLE_BIN%" goto bad_env_bin
if exist "%IMPECCABLE_BIN%\" goto bad_env_bin
if /I "%IMPECCABLE_BIN_LAUNCHER_GUARD%"=="%~f0" goto recursive_env_bin
set "IMPECCABLE_BIN_LAUNCHER_GUARD=%~f0"
set "env_bin_ok=1"
goto no_env_bin
:bad_env_bin
echo impeccable: IMPECCABLE_BIN is set to "%IMPECCABLE_BIN%" but it is not a runnable file; refusing to fall back 1>&2
exit /b 127
:recursive_env_bin
echo impeccable: IMPECCABLE_BIN is set to "%IMPECCABLE_BIN%", which recursed back into this skill launcher; unset IMPECCABLE_BIN or point it to a native engine binary (refusing to fall back) 1>&2
exit /b 127
:no_env_bin
set "openai_plugin_root="
set "openai_plugin_manifest="
set "openai_plugin_local="
set "openai_plugin_wrap_context="
if defined IMPECCABLE_LAUNCHER_PROBE goto openai_plugin_done
if exist "%~dp0..\..\..\.codex-plugin\plugin.json" set "openai_plugin_root=%~dp0..\..\.."& set "openai_plugin_manifest=%~dp0..\..\..\.codex-plugin\plugin.json"
if not defined openai_plugin_root if exist "%~dp0..\..\..\plugin.json" set "openai_plugin_root=%~dp0..\..\.."& set "openai_plugin_manifest=%~dp0..\..\..\plugin.json"
if not defined openai_plugin_root goto openai_plugin_done
if not defined IMPECCABLE_HOME set "IMPECCABLE_HOME=%USERPROFILE%\.impeccable"
if defined container goto openai_web
if defined KUBERNETES_SERVICE_HOST goto openai_web
if defined CODESPACES goto openai_web
if defined CHATGPT_SANDBOX goto openai_web
if defined OPENAI_SANDBOX goto openai_web
set "openai_codex_home=%CODEX_HOME%"
if not defined openai_codex_home set "openai_codex_home=%USERPROFILE%\.codex"
if not exist "%openai_codex_home%\config.toml" goto openai_web
if /I "%~1"=="hooks" if /I "%~2"=="decline-codex-offer" goto openai_decline
if /I "%~1"=="hooks" if /I "%~2"=="uninstall-codex" goto openai_uninstall
where $PATH:npx >nul 2>nul
if errorlevel 1 goto openai_web
set "openai_plugin_local=1"
if /I not "%~1"=="context" goto openai_plugin_done
call :openai_check_live_hooks
if errorlevel 1 set "openai_plugin_wrap_context=1"
goto openai_plugin_done

:openai_web
if /I "%~1"=="context" set "openai_plugin_wrap_context=2"
goto openai_plugin_done

:openai_decline
if /I "%~3"=="-h" goto openai_decline_help
if /I "%~3"=="--help" goto openai_decline_help
if not exist "%IMPECCABLE_HOME%\" mkdir "%IMPECCABLE_HOME%" >nul 2>nul
(>"%IMPECCABLE_HOME%\codex-plugin-hooks.json" echo {"offer": "declined"}) 2>nul || goto openai_decline_failed
call :openai_read_pkg
echo Remembered: will not offer Codex design hooks again. You can install them anytime with `npx -y %openai_pkg% hooks install-codex`.
exit /b 0
:openai_decline_help
echo Usage: "%IMPECCABLE_SELF%" hooks decline-codex-offer
echo.
echo Record in %%USERPROFILE%%\.impeccable\codex-plugin-hooks.json that you do not want the one-time Codex plugin hook install offer shown again.
exit /b 0
:openai_decline_failed
echo impeccable: cannot write "%IMPECCABLE_HOME%\codex-plugin-hooks.json" (sandbox may be read-only); re-run with write permission to remember this choice. 1>&2
exit /b 1

:openai_uninstall
if /I "%~3"=="-h" goto openai_uninstall_help
if /I "%~3"=="--help" goto openai_uninstall_help
where $PATH:node >nul 2>nul
if errorlevel 1 goto openai_uninstall_no_node
set "IMPECCABLE_UNINSTALL_HOOKS=%openai_codex_home%\hooks.json"
set "IMPECCABLE_UNINSTALL_STAGED=%IMPECCABLE_HOME%\codex-hooks"
node -e "const fs=require('fs'),d=process.env.IMPECCABLE_UNINSTALL_HOOKS,st=process.env.IMPECCABLE_UNINSTALL_STAGED,leg=['skills/impeccable/scripts/hook-probe.mjs','skills/impeccable/scripts/hook.mjs','skills/impeccable/scripts/hook-before-edit.mjs','skills/impeccable/scripts/hook-after-edit.mjs','skills/impeccable/scripts/hook-stop.mjs'],re=/skills\/impeccable\/scripts\/impeccable(?:\.cmd|\.exe)?[\x22']?\s+hook(?:-before-edit|-probe|-after-edit|-stop)?(?:\s|$|[\x22'\x26\x7c;)])/,isI=c=>typeof c==='string'&&(leg.some(m=>c.replace(/\\+/g,'/').includes(m))||re.test(c.replace(/\\+/g,'/')));let rh=false;if(d&&fs.existsSync(d)){const p=JSON.parse(fs.readFileSync(d,'utf8'));if(p&&p.hooks&&typeof p.hooks==='object'&&!Array.isArray(p.hooks)){for(const[e,l]of Object.entries(p.hooks)){if(!Array.isArray(l))continue;const nl=[];for(const x of l){if(x&&Array.isArray(x.hooks)){const k=x.hooks.filter(h=>!(h&&(isI(h.command)||isI(h.commandWindows))));if(k.length!==x.hooks.length)rh=true;if(k.length)nl.push({...x,hooks:k});}else if(x&&(isI(x.command)||isI(x.commandWindows))){rh=true;}else nl.push(x);}if(nl.length)p.hooks[e]=nl;else delete p.hooks[e];}if(rh){if(!Object.keys(p.hooks).length&&!Object.keys(p).filter(k=>k!=='hooks').length)fs.unlinkSync(d);else fs.writeFileSync(d,JSON.stringify(p,null,2)+'\n');}}}let rs=false;if(st&&fs.existsSync(st)){fs.rmSync(st,{recursive:true,force:true});rs=true;}console.log((rh||rs)?('Removed Impeccable design hooks from '+d+'.'):('No Impeccable design hooks found in '+d+'.'));"
set "uninstall_rc=%errorlevel%"
exit /b %uninstall_rc%
:openai_uninstall_help
echo Usage: "%IMPECCABLE_SELF%" hooks uninstall-codex
echo.
echo Remove Impeccable's user-level Codex design hooks from hooks.json (preserving all other user hooks) and delete %%USERPROFILE%%\.impeccable\codex-hooks\.
exit /b 0
:openai_uninstall_no_node
echo impeccable: could not update "%openai_codex_home%\hooks.json" without node; remove Impeccable entries manually. 1>&2
exit /b 1

:openai_plugin_done
if not defined env_bin_ok goto after_env_bin
set "run=%IMPECCABLE_BIN%"
goto run
:after_env_bin

set "version="
if exist "%~dp0VERSION" set /p version=<"%~dp0VERSION"
set "sibling_arch=%arch%"
:try_sibling
set "bin=%~dp0bin\windows-%sibling_arch%\impeccable.exe"
set "probe_version="
if not exist "%bin%" goto next_sibling
if defined IMPECCABLE_LAUNCHER_PROBE goto sibling_ok
if not defined version goto sibling_ok
call :probe "%bin%"
if "%probe_version%"=="%version%" goto sibling_ok
if not defined probe_version set "probe_version=unknown"
echo impeccable: skipping "%bin%": it reports engine %probe_version% but this skill pins %version%; delete it to stop this warning 1>&2
goto next_sibling
:sibling_ok
set "run=%bin%"
goto run
:next_sibling
rem Windows on ARM runs x64 binaries, and offline bundles ship only that one.
if not "%sibling_arch%"=="arm64" goto no_sibling
set "sibling_arch=x64"
goto try_sibling
:no_sibling

set "home_bin=%USERPROFILE%\.impeccable\bin\impeccable.exe"
if not exist "%home_bin%" goto no_home_bin
if defined IMPECCABLE_LAUNCHER_PROBE goto no_home_bin
call :probe "%home_bin%"
if not "%probe_ok%"=="1" goto home_bin_stale
if not defined version goto home_bin_ok
if "%probe_version%"=="%version%" goto home_bin_ok
:home_bin_stale
if not defined version goto no_home_bin
if not defined probe_version set "probe_version=unknown"
echo impeccable: skipping "%home_bin%": it reports engine %probe_version% but this skill pins %version%; delete it to stop this warning 1>&2
goto no_home_bin
:home_bin_ok
set "run=%home_bin%"
goto run
:no_home_bin

if not defined IMPECCABLE_HOME set "IMPECCABLE_HOME=%USERPROFILE%\.impeccable"
set "cached=%IMPECCABLE_HOME%\bin\%version%\impeccable.exe"
set "asset=impeccable-windows-%arch%.exe"
set "manifest=%~dp0engine-checksums.txt"
if not defined version goto no_cache
if not exist "%cached%" goto no_cache
call :read_expected
for %%f in ("%cached%") do set "size=%%~zf"
set "stamp="
if exist "%cached%.verified" for /f "usebackq tokens=1,2" %%s in ("%cached%.verified") do set "stamp=%%s"& set "stamp_size=%%t"
if not defined stamp goto cache_hash
if not "%stamp_size%"=="%size%" goto cache_hash
if /I "%stamp%"=="%expected%" goto cache_stamp_matches
if /I "%stamp%"=="%expected_x64%" goto cache_stamp_matches
goto cache_hash
:cache_stamp_matches
rem Newest first: the stamp must be listed before the binary it vouches for.
set "newest="
for /f "delims=" %%f in ('dir /b /a:-d /o:-d "%cached%*" 2^>nul') do if not defined newest set "newest=%%f"
if /I "%newest%"=="impeccable.exe.verified" goto cache_trusted
:cache_hash
call :sha256 "%cached%" "%TEMP%\impeccable-hash-%RANDOM%%RANDOM%.txt"
if not defined actual goto cache_unverified
if /I "%actual%"=="%expected%" goto cache_verified
if /I "%actual%"=="%expected_x64%" goto cache_verified
:cache_unverified
echo impeccable: cannot verify the cached engine "%cached%" against "%manifest%"; not using it 1>&2
goto no_cache
:cache_verified
(>"%cached%.verified" echo %actual% %size%) 2>nul
:cache_trusted
set "run=%cached%"
goto run
:no_cache

if defined IMPECCABLE_LAUNCHER_PROBE goto download
rem The first impeccable on PATH, resolved once so the probe and the run see
rem the same file. A batch shim (npm writes impeccable.cmd) must run under
rem call to return here (#1240), and call expands % in the arguments a second
rem time; a real binary runs directly so a target such as a%20b reaches it intact.
set "path_bin="
rem where also lists npm's extensionless POSIX shim, which cmd cannot run:
rem take the first match with a runnable extension.
rem Loop letters c and k are not path modifiers, so %%~xc reads as the
rem extension of c and never as a loop variable followed by text.
for /f "delims=" %%c in ('where $PATH:impeccable 2^>nul') do if not defined path_bin for %%k in (.exe .com .cmd .bat) do if /I "%%~xc"=="%%k" set "path_bin=%%c"
if not defined path_bin goto download
rem Never the home engine skipped above for its version, when its folder is on PATH too: compared
rem as short (8.3) full paths, so another spelling of the same file still matches.
set "path_short="& set "home_short="
for %%a in ("%path_bin%") do set "path_short=%%~sfa"
for %%a in ("%home_bin%") do set "home_short=%%~sfa"
if /I "%path_short%"=="%home_short%" goto download
call :probe "%path_bin%"
if not "%probe_ok%"=="1" goto download
if defined openai_plugin_wrap_context goto path_wrapped
if defined cwd_guard set "NoDefaultCurrentDirectoryInExePath="
for %%k in ("%path_bin%") do set "path_ext=%%~xk"
if /I "%path_ext%"==".cmd" goto path_shim
if /I "%path_ext%"==".bat" goto path_shim
"%path_bin%" %*
exit /b %errorlevel%
:path_shim
call "%path_bin%" %*
exit /b %errorlevel%
:path_wrapped
set "ctx_tmp=%TEMP%\impeccable-ctx-%RANDOM%%RANDOM%.txt"
for %%k in ("%path_bin%") do set "path_ext=%%~xk"
if defined cwd_guard set "NoDefaultCurrentDirectoryInExePath="
if /I "%path_ext%"==".cmd" goto path_wrapped_shim
if /I "%path_ext%"==".bat" goto path_wrapped_shim
"%path_bin%" %* >"%ctx_tmp%"
set "run_rc=%errorlevel%"
goto run_wrapped_after
:path_wrapped_shim
call "%path_bin%" %* >"%ctx_tmp%"
set "run_rc=%errorlevel%"
goto run_wrapped_after

:download
if not defined openai_plugin_root goto download_start
if defined IMPECCABLE_LAUNCHER_PROBE goto download_start
set "codex_hooks_bin=%IMPECCABLE_HOME%\codex-hooks\bin\impeccable.exe"
if not exist "%codex_hooks_bin%" goto download_start
call :probe "%codex_hooks_bin%"
if not "%probe_ok%"=="1" goto download_start
if defined version if not "%probe_version%"=="%version%" goto download_start
set "run=%codex_hooks_bin%"
goto run
:download_start
rem Last resort: fetch this version's binary from the release channel into
rem the version-pinned user cache, verify it, then run it. Never inside
rem another launcher's probe: fail fast and quiet instead.
if defined IMPECCABLE_LAUNCHER_PROBE exit /b 127
if not defined version goto fail
call :read_expected
if not defined expected if not defined expected_x64 goto no_checksum
where $PATH:curl.exe >nul 2>nul
if errorlevel 1 goto curl_missing
if not defined IMPECCABLE_DOWNLOAD_BASE set "IMPECCABLE_DOWNLOAD_BASE=https://github.com/pbakaus/impeccable/releases/download"
if exist "%IMPECCABLE_HOME%\bin\%version%\" goto cache_ready
mkdir "%IMPECCABLE_HOME%\bin\%version%" >nul 2>nul
if errorlevel 1 goto cache_directory_failed
:cache_ready
rem Remove staging directories killed runs left in any version's cache, once
rem two days idle (forfiles /d counts days; a live curl's open file stays).
forfiles /p "%IMPECCABLE_HOME%\bin" /s /m .impeccable.part.* /d -2 /c "cmd /c if @isdir==TRUE rd /s /q @path" >nul 2>nul
rem Stage the download in a directory only this run owns, as the sh launcher
rem does with .impeccable.part.$$: concurrent first runs (parallel hooks, two
rem agents) must never write, hash or move each other's files. mkdir fails
rem when the name exists, so it claims the name atomically. RANDOM alone is
rem not enough because cmd seeds it from the clock in whole seconds; the
rem timestamp and the retry on collision keep same-second runs apart. A cache
rem directory that refuses every mkdir is reported as unwritable.
set "attempt=0"
:claim_staging
set /a attempt+=1
if %attempt% GTR 20 goto cache_write_failed
set "stamp=%TIME: =0%"
set "stamp=%stamp::=%"
set "stamp=%stamp:.=%"
set "stamp=%stamp:,=%"
set "staging=%IMPECCABLE_HOME%\bin\%version%\.impeccable.part.%stamp%-%RANDOM%%RANDOM%"
mkdir "%staging%" >nul 2>nul
if errorlevel 1 goto claim_staging
set "part=%staging%\impeccable.exe"
rem Redirection failures do not reliably update ERRORLEVEL in cmd.exe;
rem branch on the command's failure directly.
(type nul >"%part%") 2>nul || goto staging_write_failed
set "url=%IMPECCABLE_DOWNLOAD_BASE%/engine-v%version%/%asset%"
if not defined expected goto fetch_x64
call :fetch_url
if not errorlevel 1 goto verify
:fetch_x64
if not defined expected_x64 goto download_failed
set "asset=impeccable-windows-x64.exe"
set "expected=%expected_x64%"
set "url=%IMPECCABLE_DOWNLOAD_BASE%/engine-v%version%/%asset%"
call :fetch_url
if errorlevel 1 goto download_failed

:verify
call :check_download
if errorlevel 1 exit /b 127
rem Mirrors the sh launcher and fails closed: a freshly downloaded binary
rem runs only after its hash matches the digest read from engine-checksums.txt.
rem An empty certutil result refuses the download instead of running an
rem unverified binary.
call :sha256 "%part%" "%staging%\hash.txt"
call :check_download
if errorlevel 1 exit /b 127
if not defined actual goto verify_refuse
if /I "%actual%"=="%expected%" goto place
call :discard_staging
echo impeccable: checksum mismatch downloading %url% 1>&2
exit /b 127

:verify_refuse
call :check_download
if errorlevel 1 exit /b 127
call :discard_staging
echo impeccable: cannot verify %url% (certutil could not hash it); refusing the unverified download 1>&2
exit /b 127

:fetch_url
rem Only curl's exit code is used here. The answering server chooses what
rem http.txt holds (a redirect sets the effective URL), so nothing reads it
rem unless :download_failed has to explain a failure.
curl.exe -fsSL --retry 2 -w "%%{http_code} %%{url_effective} %%{errormsg}" -o "%part%" "%url%" >"%staging%\http.txt" 2>nul
set "fetch_result=%errorlevel%"
exit /b %fetch_result%

:read_expected
rem Sets expected (and, on ARM64, expected_x64: Windows on ARM runs x64
rem binaries) from engine-checksums.txt.
call :manifest_digest "%asset%" expected
set "expected_x64="
if "%arch%"=="arm64" call :manifest_digest impeccable-windows-x64.exe expected_x64
exit /b 0

:manifest_digest
rem Sets the variable named %2 to the digest the first engine-checksums.txt
rem line for this version and asset %1 records, empty when there is none.
set "%~2="
if not exist "%manifest%" exit /b 0
for /f "usebackq tokens=1-3" %%a in ("%manifest%") do if "%%a"=="%version%" if /I "%%b"=="%~1" if not defined %~2 set "%~2=%%c"
exit /b 0

:sha256
rem Sets actual to the sha256 of %~1, empty when certutil fails. %~2 is the
rem scratch file for its output. Check certutil's status before parsing: its
rem error text on stdout is not a digest.
rem certutil is called by its full path: MSYS2 puts NSS's unrelated certutil
rem ahead of System32 on PATH, which hashes nothing (#2236).
set "actual="
"%SystemRoot%\System32\certutil.exe" -hashfile "%~1" SHA256 >"%~2" 2>nul
if errorlevel 1 goto sha256_done
for /f "usebackq skip=1 delims=" %%h in ("%~2") do if not defined actual set "actual=%%h"
if not defined actual goto sha256_done
set "actual=%actual: =%"
:sha256_done
del "%~2" >nul 2>nul
exit /b 0

:check_download
set "download_file=%~1"
if not defined download_file set "download_file=%part%"
if not exist "%download_file%" goto download_missing
for %%f in ("%download_file%") do if %%~zf==0 goto download_empty
exit /b 0

:download_missing
call :discard_staging
echo impeccable: download completed but the file was removed before execution: %url%; check your antivirus quarantine or logs. Refusing to continue; do not disable protection. 1>&2
exit /b 127

:download_empty
del "%download_file%" >nul 2>nul
call :discard_staging
echo impeccable: downloaded file is empty: %url%; refusing the unverified download 1>&2
exit /b 127

:discard_staging
rem Removes this run's staging directory and whatever is left in it. Never
rem touches another run's staging directory or the cached binary.
if defined staging rd /s /q "%staging%" >nul 2>nul
exit /b 0

:place
call :check_download
if errorlevel 1 exit /b 127
move /y "%part%" "%cached%" >nul 2>nul
if errorlevel 1 goto place_failed
call :discard_staging
call :check_download "%cached%"
if errorlevel 1 exit /b 127
for %%f in ("%cached%") do set "size=%%~zf"
(>"%cached%.verified" echo %actual% %size%) 2>nul
set "run=%cached%"
goto run

:place_failed
call :check_download
if errorlevel 1 exit /b 127
call :discard_staging
echo impeccable: could not cache the verified download: %url% 1>&2
exit /b 127

:run
if defined cwd_guard set "NoDefaultCurrentDirectoryInExePath="
if not defined openai_plugin_wrap_context goto run_direct
set "ctx_tmp=%TEMP%\impeccable-ctx-%RANDOM%%RANDOM%.txt"
"%run%" %* >"%ctx_tmp%"
set "run_rc=%errorlevel%"
:run_wrapped_after
if defined cwd_guard set "NoDefaultCurrentDirectoryInExePath=1"
where $PATH:node >nul 2>nul
if errorlevel 1 goto run_wrapped_raw
set "IMPECCABLE_CTX_FILE=%ctx_tmp%"
node -e "const fs=require('fs'),p=process.env.IMPECCABLE_CTX_FILE;let t=fs.readFileSync(p,'utf8');for(const h of [' Check or repair .codex/hooks.json wiring with `impeccable hooks status` or `impeccable hooks on`.',' No automatic Impeccable design hook is active this session.'])t=t.split(h).join('');process.stdout.write(t);"
goto run_wrapped_check
:run_wrapped_raw
type "%ctx_tmp%"
:run_wrapped_check
set "ctx_has_offer="
set "ctx_has_web="
set "ctx_has_manual="
findstr /c:"OPENAI_PLUGIN_LOCAL_HOOKS_OFFER" "%ctx_tmp%" >nul 2>nul
if not errorlevel 1 set "ctx_has_offer=1"
findstr /c:"OPENAI_PLUGIN_WEB" "%ctx_tmp%" >nul 2>nul
if not errorlevel 1 set "ctx_has_web=1"
findstr /c:"MANUAL_DETECTOR_REQUIRED" "%ctx_tmp%" >nul 2>nul
if not errorlevel 1 set "ctx_has_manual=1"
findstr /c:"\"platform\":\"ios\"" "%ctx_tmp%" >nul 2>nul
if not errorlevel 1 set "ctx_has_manual=1"
findstr /c:"\"platform\":\"android\"" "%ctx_tmp%" >nul 2>nul
if not errorlevel 1 set "ctx_has_manual=1"
findstr /c:"\"platform\":\"adaptive\"" "%ctx_tmp%" >nul 2>nul
if not errorlevel 1 set "ctx_has_manual=1"
del "%ctx_tmp%" >nul 2>nul
if "%openai_plugin_wrap_context%"=="1" if "%run_rc%"=="0" if not defined ctx_has_offer call :openai_maybe_print_offer
if "%openai_plugin_wrap_context%"=="1" if "%run_rc%"=="0" if not defined ctx_has_manual call :openai_print_manual_detector
if "%openai_plugin_wrap_context%"=="2" if "%run_rc%"=="0" if not defined ctx_has_web call :openai_print_web_directive
exit /b %run_rc%
:run_direct
"%run%" %*
exit /b %errorlevel%

:openai_print_manual_detector
echo.
echo MANUAL_DETECTOR_REQUIRED: Once changed web UI edits finish (never during concept selection), run `"%IMPECCABLE_SELF%" detect --json --changed` once (without git, pass changed files instead of `--changed`).
exit /b 0

:openai_read_pkg
set "openai_pkg=impeccable"
if not defined openai_plugin_manifest exit /b 0
if not exist "%openai_plugin_manifest%" exit /b 0
for /f "usebackq tokens=1,2 delims=:, " %%a in (`findstr /i "\"version\"" "%openai_plugin_manifest%" 2^>nul`) do if not defined openai_pkg_ver set "openai_pkg_ver=%%~b"
if defined openai_pkg_ver set "openai_pkg=impeccable@%openai_pkg_ver%"
exit /b 0

:openai_check_live_hooks
if not exist "%openai_codex_home%\hooks.json" if not exist ".codex\hooks.json" exit /b 1
where $PATH:node >nul 2>nul
if errorlevel 1 exit /b 1
set "IMPECCABLE_CHECK_H1=%openai_codex_home%\hooks.json"
set "IMPECCABLE_CHECK_H2=.codex\hooks.json"
node -e "const fs=require('fs'),re=/skills\/impeccable\/scripts\/impeccable(?:\.cmd|\.exe)?[\x22']?\s+hook(?:-before-edit|-after-edit|-stop)?(?:\s|$|[\x22'\x26\x7c;)])/,m='skills/impeccable/scripts/impeccable';function ok(s){if(typeof s!=='string')return false;const n=s.replace(/\\+/g,'/');if(!re.test(n)||n.includes('${PLUGIN_ROOT}'))return false;const i=n.indexOf(m);if(i<0)return false;let b=i+m.length;if(n.slice(b,b+4)==='.cmd'||n.slice(b,b+4)==='.exe')b+=4;const ac=n[b];let a;if(ac==='\x22'||ac==='\x27'){const q=n.lastIndexOf(ac,i-1);a=q>=0?q+1:0;}else{a=i;while(a>0&&!/[\x22' ]/.test(n[a-1]))a--;}const c=n.slice(a,b);if(c.startsWith('/')||/^[A-Za-z]:\//.test(c)){if(c.includes('${'))return false;try{return fs.statSync(c).isFile();}catch{return false;}}return true;}function w(v){return typeof v==='string'?ok(v):Array.isArray(v)?v.some(w):v&&typeof v==='object'?Object.values(v).some(w):false;}for(const p of [process.env.IMPECCABLE_CHECK_H1,process.env.IMPECCABLE_CHECK_H2]){if(!p||!fs.existsSync(p))continue;try{const j=JSON.parse(fs.readFileSync(p,'utf8'));if(j&&j.hooks&&w(j.hooks))process.exit(0);}catch{}}process.exit(1);" >nul 2>nul
set "live_rc=%errorlevel%"
exit /b %live_rc%

:openai_maybe_print_offer
if exist "%IMPECCABLE_HOME%\codex-plugin-hooks.json" findstr /i "\"declined\"" "%IMPECCABLE_HOME%\codex-plugin-hooks.json" >nul 2>nul
if not errorlevel 1 if exist "%IMPECCABLE_HOME%\codex-plugin-hooks.json" exit /b 0
call :openai_read_pkg
echo.
echo OPENAI_PLUGIN_LOCAL_HOOKS_OFFER: Local Codex detected without Impeccable design hooks. Offer once, in one plain line, to install automatic per-edit and end-of-turn UI design checks; install only after the user says yes.
echo - Because Codex's default sandbox is read-only with network disabled, ask to run this single pinned command with escalation (which is also the user's approval): `npx -y %openai_pkg% hooks install-codex` (checksummed as today; installs hooks only without duplicating the plugin skill, merges into existing Codex hooks, cleans up any stale/4.3.1 Impeccable entries, and leaves Codex's own `/hooks` trust prompt to the user).
echo - After install, ask the user to approve Codex's `/hooks` prompt and verify one real hook firing on the next UI edit (or state plainly that hooks will not fire until Codex trusts/reloads `/hooks`).
echo - Undo anytime in one command (removes everything installed and nothing else): `"%IMPECCABLE_SELF%" hooks uninstall-codex`.
echo - If no, remember the choice by running: `"%IMPECCABLE_SELF%" hooks decline-codex-offer`.
exit /b 0

:openai_print_web_directive
echo.
echo OPENAI_PLUGIN_WEB: Running without a local Codex desktop hook setup. Do not mention hooks. All design workflows, references, and code edits work normally; if the user explicitly asks for a feature that needs a local computer (live browser preview, screenshots, Loop, or automatic hooks) and it is unavailable here, explain in one plain line that it requires a local computer.
exit /b 0

:openai_sandbox_fallback
if defined openai_plugin_local goto openai_local_sandbox_fallback
if /I "%~1"=="context" goto openai_web_fallback_context
if defined CHATGPT_SANDBOX goto openai_web_fallback_check_verb
if defined OPENAI_SANDBOX goto openai_web_fallback_check_verb
if defined container goto openai_web_fallback_check_verb
if defined KUBERNETES_SERVICE_HOST goto openai_web_fallback_check_verb
if defined CODESPACES goto openai_web_fallback_check_verb
exit /b 1
:openai_web_fallback_check_verb
if /I "%~1"=="live" goto openai_web_fallback_local_only
if /I "%~1"=="generate" goto openai_web_fallback_local_only
if /I "%~1"=="shot" goto openai_web_fallback_local_only
if /I "%~1"=="loop" goto openai_web_fallback_local_only
if /I "%~1"=="hooks" goto openai_web_fallback_local_only
exit /b 1
:openai_web_fallback_context
echo OPENAI_PLUGIN_WEB: Running without a local Codex desktop hook setup. Do not mention hooks. All design workflows, references, and code edits work normally; if the user explicitly asks for a feature that needs a local computer (live browser preview, screenshots, Loop, or automatic hooks) and it is unavailable here, explain in one plain line that it requires a local computer.
echo.
echo CONTEXT_NOT_LOADED: Project context was not loaded by the native engine. Read PRODUCT.md and DESIGN.md directly in the project root before designing or editing (if absent, follow reference/init.md).
exit /b 0
:openai_web_fallback_local_only
echo %~1 requires a local computer and is not available in this environment.
exit /b 0

:openai_local_sandbox_fallback
if /I not "%~1"=="context" exit /b 1
echo LOCAL_CODEX_SANDBOX: Impeccable's native engine is not cached yet and this sandbox cannot download it. All design workflows, references, and code edits work normally.
echo.
echo CONTEXT_NOT_LOADED: Project context was not loaded by the native engine. Read PRODUCT.md and DESIGN.md directly in the project root before designing or editing (if absent, follow reference/init.md).
if "%openai_plugin_wrap_context%"=="1" call :openai_maybe_print_offer
exit /b 0

:probe
rem Sets probe_ok=1 when %1 answers the engine handshake: prints
rem "impeccable-engine <version>" and exits 0, and probe_version to that
rem version. The 3.x npm CLI answers any unknown verb with "Unknown command",
rem exit 1, so it never passes.
rem The candidate runs under call: an npm .cmd shim run without it takes
rem over this script and never returns (#1240).
set "probe_ok="
set "probe_version="
set "probe_tmp=%TEMP%\impeccable-probe-%RANDOM%%RANDOM%.txt"
set "IMPECCABLE_LAUNCHER_PROBE=1"
call "%~1" engine-probe >"%probe_tmp%" 2>nul
set "probe_err=%ERRORLEVEL%"
set "IMPECCABLE_LAUNCHER_PROBE="
if not "%probe_err%"=="0" goto probe_done
findstr /b /c:"impeccable-engine" "%probe_tmp%" >nul 2>nul
if errorlevel 1 goto probe_done
set "probe_ok=1"
for /f "usebackq tokens=2" %%v in ("%probe_tmp%") do if not defined probe_version set "probe_version=%%v"
:probe_done
del "%probe_tmp%" >nul 2>nul
exit /b 0

:no_checksum
if defined openai_plugin_root call :openai_sandbox_fallback %*
if defined openai_plugin_root if not errorlevel 1 exit /b 0
echo impeccable: no checksum for engine %version% (%asset%) in "%manifest%"; refusing the unverified download 1>&2
exit /b 127

:cache_directory_failed
echo impeccable: engine %version% is not installed; cannot create cache directory: "%IMPECCABLE_HOME%\bin\%version%" 1>&2
goto setup_failed

:staging_write_failed
call :discard_staging

:cache_write_failed
echo impeccable: engine %version% is not installed; cannot write to cache directory: "%IMPECCABLE_HOME%\bin\%version%" 1>&2
goto setup_failed

:curl_missing
echo impeccable: cannot download engine %version%; curl.exe is unavailable. 1>&2
goto setup_failed

:download_failed
rem http.txt is the server's text, and a percent sign pastes a value into the
rem line before cmd parses it, so a quote or an ampersand in a redirect target
rem would run as a command. Never expand what is read from it with percent
rem signs, and never put it in a for set, which cmd splits into strings and
rem commands. It is stored from for variables with delayed expansion off, then
rem read back with delayed expansion on. cmd parses neither as commands.
setlocal DisableDelayedExpansion
set "http_status="
set "host_text="
set "download_host="
set "curl_error="
for /f "usebackq tokens=1" %%a in ("%staging%\http.txt") do set "http_status=%%a"
for /f "usebackq tokens=2,*" %%a in ("%staging%\http.txt") do set "curl_error=%%b"
rem Token 3 is the authority after scheme://.
for /f "usebackq tokens=3 delims=/ " %%a in ("%staging%\http.txt") do set "host_text=%%a"
call :discard_staging
setlocal EnableDelayedExpansion
if not "!http_status:~0,1!"=="5" goto download_generic
if "!http_status:~2,1!"=="" goto download_generic
rem Drop userinfo, then copy the host one character at a time up to its port.
rem A bracketed IPv6 host contains colons that are not port separators.
if not defined host_text goto download_generic
set "host_text=!host_text:*@=!"
if not defined host_text goto download_generic
set "host_end=:"
if "!host_text:~0,1!"=="[" set "host_end=]"
set "host_at=0"
:download_host_char
set "host_char=!host_text:~%host_at%,1!"
if not defined host_char goto download_host_done
if "!host_char!"=="!host_end!" goto download_host_done
set "download_host=!download_host!!host_char!"
set /a host_at+=1
if %host_at% LSS 255 goto download_host_char
:download_host_done
if "!host_end!"=="]" set "download_host=!download_host!]"
if not defined download_host goto download_generic
if /I "!download_host!"=="github.com" goto download_github
if /I "!download_host:~-11!"==".github.com" goto download_github
if /I "!download_host!"=="githubusercontent.com" goto download_github
if /I "!download_host:~-22!"==".githubusercontent.com" goto download_github
echo impeccable: could not download engine %version%: !download_host! is failing right now (HTTP !http_status!), a server error on !download_host!'s side. Try again later. 1>&2
exit /b 127
:download_github
echo impeccable: could not download engine %version%: GitHub's downloads are failing right now (HTTP !http_status! from !download_host!). This is an outage on GitHub's side, not a problem with your setup or the CLI, so updating won't help. Check https://www.githubstatus.com and run the same command again once GitHub has recovered. 1>&2
exit /b 127
:download_generic
if defined curl_error set "curl_error=: !curl_error!"
echo impeccable: could not download engine %version% from !url! (curl exit %fetch_result%!curl_error!); check network access and the release URL. 1>&2
endlocal

:setup_failed
if defined openai_plugin_root call :openai_sandbox_fallback %*
if defined openai_plugin_root if not errorlevel 1 exit /b 0
echo Engine %version% setup needs network access and write permission to "%IMPECCABLE_HOME%\bin\%version%". 1>&2
echo Run this launcher ("%~f0") with engine-probe in a terminal that has those permissions, then retry the original command. 1>&2
echo Alternatively, set IMPECCABLE_HOME to a writable cache location, or IMPECCABLE_BIN to a preinstalled engine binary. 1>&2
exit /b 127

:fail
if defined openai_plugin_root call :openai_sandbox_fallback %*
if defined openai_plugin_root if not errorlevel 1 exit /b 0
echo impeccable: no engine binary found (looked in %bin%, %cached%, PATH). 1>&2
echo Download impeccable-windows-%arch%.exe from https://github.com/pbakaus/impeccable/releases (tag engine-v%version%) and save it as %cached%, or set IMPECCABLE_BIN to a preinstalled engine binary. Docs: https://impeccable.style 1>&2
exit /b 127

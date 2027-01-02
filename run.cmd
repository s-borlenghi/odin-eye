@echo off
rem Builds and starts the desktop app.
rem   run         build it and open it
rem   run dev     open it and update it while you change the code
rem   run test    run all tests and checks
rem   run package make the installer and the zip file, in target\package
rem   run release run all tests, then publish the next version on GitHub
setlocal
cd /d "%~dp0app" || exit /b 1

where cargo >nul 2>nul || (echo Rust is missing. Get it from https://rustup.rs & exit /b 1)
where npm >nul 2>nul || (echo Node.js is missing. Get it from https://nodejs.org & exit /b 1)
if not exist node_modules (call npm ci || exit /b 1)

if "%~1"=="" goto build
if /i "%~1"=="dev" goto dev
if /i "%~1"=="test" goto test
if /i "%~1"=="package" goto package
if /i "%~1"=="release" goto release
echo Unknown word "%~1". Use: run, run dev, run test, run package or run release
exit /b 2

:build
call npx tauri build --no-bundle || (echo The build failed. If the app is still open, close it and try again. & exit /b 1)
start "" "%~dp0target\release\odin-eye-app.exe"
exit /b 0

:dev
call npx tauri dev
exit /b %errorlevel%

:package
node scripts/package.mjs
exit /b %errorlevel%

:release
call "%~f0" test || exit /b 1
cd /d "%~dp0app"
node scripts/release.ts %2
exit /b %errorlevel%

:test
call npm test || exit /b 1
call npm run build || exit /b 1
cd ..
cargo fmt --all --check || exit /b 1
cargo clippy --workspace --all-targets -- -D warnings || exit /b 1
cargo test --workspace || exit /b 1
echo Everything passed.

@echo off
:: ============================================================
::  TKS Node Launcher for Windows
::  Joins TKS Network via direct TCP 30333 and WSS seeds (Cloudflare 443)
:: ============================================================

setlocal

set BINARY=%~dp0tks-chain-node.exe
set CHAINSPEC=%~dp0tks-network-spec-raw.json
set DATA_DIR=%USERPROFILE%\.tks\data
set NODE_NAME=TKS-Node-%COMPUTERNAME%

echo ============================================
echo   TKS Network Node (Windows)
echo   Name:  %NODE_NAME%
echo   Data:  %DATA_DIR%
echo   Seeds: 1 TCP + 6 WSS bootnodes
echo ============================================
echo.

if not exist "%DATA_DIR%" mkdir "%DATA_DIR%"

"%BINARY%" ^
  --chain "%CHAINSPEC%" ^
  --bootnodes "/ip4/144.91.122.247/tcp/30333/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --bootnodes "/dns/seed.tokenkickstarter.com/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --bootnodes "/dns/seed.tkstoken.com/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --bootnodes "/dns/seed.tksscan.com/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --bootnodes "/dns/seed.tokenkickstarter.ink/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --bootnodes "/dns/seed.tokenkickstarter.xyz/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --bootnodes "/dns/seed.tokenkickstarter.pw/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88" ^
  --base-path "%DATA_DIR%" ^
  --port 30333 ^
  --rpc-port 9944 ^
  --rpc-external ^
  --rpc-cors all ^
  --name "%NODE_NAME%" ^
  --log info

pause

# Run a TKS + Cipher Community Peer Node

Anyone running a TKS fullnode or validator can host a Cipher Relay + HyperSwarm + WebSocket Signal peer, increasing decentralization, <1s push coverage, and 2-hop onion anonymity.

## 1. Quick Start

```bash
cp ../tks-network-spec-raw.json ./chainspec-raw.json
cp .env.community.example .env
# Edit .env with your domain (relay.yourdomain.com / signal.yourdomain.com)
docker compose -f docker-compose.community.yml up -d
```

## 2. Firewall Ports
Open TCP ports:
- `30333` — TKS Substrate P2P
- `4001` — Cipher HyperSwarm libp2p mesh

## 3. Zero-Logging Nginx Config

```nginx
server {
    listen 443 ssl http2;
    server_name relay.yourdomain.com;
    access_log off;

    location / {
        proxy_pass http://127.0.0.1:4002;
        proxy_http_version 1.1;
        proxy_set_header Host 127.0.0.1:4002;
        # Strip client IP headers for user anonymity
        proxy_set_header X-Real-IP "";
        proxy_set_header X-Forwarded-For "";
    }
}

server {
    listen 443 ssl http2;
    server_name signal.yourdomain.com;
    access_log off;

    location /ws {
        proxy_pass http://127.0.0.1:4003/ws;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header X-Real-IP "";
        proxy_set_header X-Forwarded-For "";
    }
}
```

## 4. Register On-Chain (Optional)
Validators can register their relay endpoint on-chain via `ShardRegistry.register_validator(region, "https://relay.yourdomain.com")` so clients automatically discover it via `tks_listSwarmValidators` and `GET /discovery` (including your `onion_pubkey` for 2-hop `<1s` onion routing).

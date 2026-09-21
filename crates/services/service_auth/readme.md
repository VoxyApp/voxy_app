# Auth Service

## Initialization

### Run valkey

```bash
sudo docker run -d -p 127.0.0.1:6379:6379 valkey/valkey:latest
```

### Run scylla

```bash
sudo docker run -d --rm -it -p 127.0.0.1:9042:9042 scylladb/scylla --smp 2
```

### Run client

```bash
cwe quick-dev
```

### Run server

```bash
cargo watch -q -c -w src/ -w .cargo/ -x "run"
```

## Gen keys

### Gen CSRF keys

```bash
# Private key
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -pkeyopt rsa_keygen_pubexp:65537 | openssl pkcs8 -topk8 -nocrypt -outform der > csrf_token.der

# Public key
 openssl rsa -in csrf_token.der -inform DER -RSAPublicKey_out -outform DER -out csrf_token.pub.der
```

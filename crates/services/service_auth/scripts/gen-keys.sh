#!/bin/bash
# switch_to_ed25519_raw.sh

set -e  # остановка при ошибке

cd ./../keys

echo "🗑️  Removing old RSA keys..."
rm -f access_token access_token.pub
rm -f refresh_token refresh_token.pub
rm -f id_token id_token.pub
rm -f csrf_token csrf_token.pub
rm -f tmp_token tmp_token.pub

echo "🔑 Generating fresh ED25519 keys in RAW binary format..."
for token_type in access_token refresh_token id_token csrf_token tmp_token; do
    # Генерируем временный PEM, потом конвертируем в raw
    openssl genpkey -algorithm ED25519 -out "${token_type}.tmp"

    # Конвертируем приватный ключ в raw бинарный формат (32 байта)
    openssl pkey -in "${token_type}.tmp" -outform DER -out "${token_type}.tmp.der"
    # Из DER извлекаем только 32 байта ключа (пропускаем ASN.1 заголовок)
    dd if="${token_type}.tmp.der" of="${token_type}.key" bs=1 skip=16 2>/dev/null

    # Извлекаем публичный ключ в raw бинарный формат (32 байта)
    openssl pkey -in "${token_type}.tmp" -pubout -outform DER -out "${token_type}.pub.tmp.der"
    # Из DER извлекаем только 32 байта публичного ключа
    dd if="${token_type}.pub.tmp.der" of="${token_type}.pub" bs=1 skip=12 2>/dev/null

    # Удаляем временные файлы
    rm -f "${token_type}.tmp" "${token_type}.tmp.der" "${token_type}.pub.tmp.der"

    # Проверяем размеры
    priv_size=$(wc -c < "${token_type}.key")
    pub_size=$(wc -c < "${token_type}.pub")

    echo "  ✅ ${token_type}.key (${priv_size} bytes) + ${token_type}.pub (${pub_size} bytes)"
done

echo "🎉 Dev environment now uses RAW ED25519 keys!"
ls -la *.key *.pub 2>/dev/null || echo "No key files found"

# Покажем содержимое первого ключа для проверки
echo -e "\n🔍 First few bytes of access_token.key (raw binary):"
hexdump -C access_token.key | head -n 2

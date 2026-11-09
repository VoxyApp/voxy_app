#!/usr/bin/env bash
#
# test-libs.sh — запускает тесты для каждого пакета в crates/libs
# и выводит сводку в конце.
#
# Всегда передаёт --all-features в cargo test.
#
# Использование:
#   ./test-libs.sh
#   ./test-libs.sh --no-capture
#   ./test-libs.sh --exclude lib_sqlx --exclude vibraudio-core
#   ./test-libs.sh -- --release --target x86_64-unknown-linux-gnu
#
# Всё после `--` уходит в cargo test без изменений.

# Пример
# ./test-libs.sh --no-capture -- --release --target x86_64-unknown-linux-gnu

set -u

LIBS_DIR="${LIBS_DIR:-crates/libs}"

# ─────────────────────────────────────────────────────────────
# Дефолтные исключения (имя пакета или имя директории).
# ─────────────────────────────────────────────────────────────
EXCLUDE_DEFAULTS=(
    "vibraudio",
    "vibravidio",

)

# Пользовательские исключения (из --exclude)
EXCLUDE_USER=()

# Флаг --no-capture
NO_CAPTURE=false

# Цвета — всегда
RED=$'\033[0;31m'
GREEN=$'\033[0;32m'
YELLOW=$'\033[0;33m'
BLUE=$'\033[0;34m'
BOLD=$'\033[1m'
RESET=$'\033[0m'

# ─────────────────────────────────────────────────────────────
# Разбор аргументов
# ─────────────────────────────────────────────────────────────
CARGO_TEST_ARGS=()

while [[ $# -gt 0 ]]; do
    case "$1" in
        --exclude=*)
            EXCLUDE_USER+=("${1#--exclude=}")
            shift
            ;;
        --exclude)
            if [[ $# -lt 2 ]]; then
                echo "${RED}Ошибка: --exclude требует значения${RESET}" >&2
                exit 2
            fi
            EXCLUDE_USER+=("$2")
            shift 2
            ;;
        --no-capture)
            NO_CAPTURE=true
            shift
            ;;
        --)
            shift
            CARGO_TEST_ARGS=("$@")
            break
            ;;
        *)
            echo "${RED}Неизвестный аргумент: $1${RESET}" >&2
            echo "Использование: $0 [--no-capture] [--exclude <pkg>]... [-- cargo-args...]" >&2
            exit 2
            ;;
    esac
done

# Объединённый список исключений
EXCLUDE=("${EXCLUDE_DEFAULTS[@]}" "${EXCLUDE_USER[@]}")

# ─────────────────────────────────────────────────────────────
# Проверки окружения
# ─────────────────────────────────────────────────────────────
if [[ ! -f "Cargo.toml" ]]; then
    echo "${RED}Ошибка: Cargo.toml не найден в текущей директории.${RESET}" >&2
    echo "Запустите скрипт из корня воркспейса." >&2
    exit 1
fi

if [[ ! -d "$LIBS_DIR" ]]; then
    echo "${RED}Ошибка: каталог '$LIBS_DIR' не найден.${RESET}" >&2
    exit 1
fi

# ─────────────────────────────────────────────────────────────
# Хелперы
# ─────────────────────────────────────────────────────────────
is_excluded() {
    local needle="$1"
    local item
    for item in "${EXCLUDE[@]}"; do
        if [[ "$item" == "$needle" ]]; then
            return 0
        fi
    done
    return 1
}

package_name() {
    local dir="$1"
    awk '
        /^\[package\]/ { in_pkg=1; next }
        /^\[/          { in_pkg=0 }
        in_pkg && /^name[[:space:]]*=/ {
            gsub(/^name[[:space:]]*=[[:space:]]*"/, "")
            gsub(/".*$/, "")
            print
            exit
        }
    ' "$dir/Cargo.toml"
}

# ─────────────────────────────────────────────────────────────
# Подготовка
# ─────────────────────────────────────────────────────────────
PASSED=()
FAILED=()
SKIPPED=()
FAILED_DETAILS=()

TMP_OUT="$(mktemp)"
trap 'rm -f "$TMP_OUT"' EXIT

# ─────────────────────────────────────────────────────────────
# Основной цикл
# ─────────────────────────────────────────────────────────────
for dir in $(find "$LIBS_DIR" -mindepth 1 -maxdepth 1 -type d | sort); do
    if [[ ! -f "$dir/Cargo.toml" ]]; then
        continue
    fi

    dir_name="$(basename "$dir")"
    pkg="$(package_name "$dir")"

    # Исключения: проверяем и имя директории, и имя пакета
    if is_excluded "$dir_name" || { [[ -n "$pkg" ]] && is_excluded "$pkg"; }; then
        label="${pkg:-$dir_name}"
        echo "${YELLOW}⏭  Пропускаю '$label' (в списке исключений)${RESET}"
        SKIPPED+=("$label (исключён)")
        continue
    fi

    if [[ -z "$pkg" ]]; then
        echo "${YELLOW}⚠ Пропускаю '$dir': не удалось определить имя пакета${RESET}"
        SKIPPED+=("$dir (нет имени пакета)")
        continue
    fi

    echo
    echo "${BLUE}${BOLD}▶ Тестирую пакет:${RESET} ${BOLD}$pkg${RESET} ${BLUE}($dir)${RESET}"
    echo "────────────────────────────────────────────────────────────"

    # Формируем аргументы для cargo test
    TEST_CMD=(cargo test -p "$pkg" --all-features --quiet "${CARGO_TEST_ARGS[@]}")

    # --no-capture транслируется в `-- --nocapture` для тест-харнесса
    if $NO_CAPTURE; then
        TEST_CMD+=(-- --nocapture)
    fi

    if "${TEST_CMD[@]}" 2>&1 | tee "$TMP_OUT"; then
        PASSED+=("$pkg")
        echo "${GREEN}✔ $pkg — OK${RESET}"
    else
        if grep -qE "no targets|no test targets|0 passed; 0 failed" "$TMP_OUT"; then
            SKIPPED+=("$pkg (нет тестов)")
            echo "${YELLOW}○ $pkg — нет тестов${RESET}"
        else
            FAILED+=("$pkg")
            FAILED_DETAILS+=("$(tail -n 30 "$TMP_OUT")")
            echo "${RED}✘ $pkg — FAILED${RESET}"
        fi
    fi
done

# ─────────────────────────────────────────────────────────────
# Сводка
# ─────────────────────────────────────────────────────────────
echo
echo "${BOLD}════════════════════════════════════════════════════════════${RESET}"
echo "${BOLD}СВОДКА${RESET}"
echo "${BOLD}════════════════════════════════════════════════════════════${RESET}"

if [[ ${#PASSED[@]} -gt 0 ]]; then
    echo "${GREEN}✔ Успешно (${#PASSED[@]}):${RESET}"
    for p in "${PASSED[@]}"; do echo "    • $p"; done
fi

if [[ ${#SKIPPED[@]} -gt 0 ]]; then
    echo "${YELLOW}○ Пропущено (${#SKIPPED[@]}):${RESET}"
    for p in "${SKIPPED[@]}"; do echo "    • $p"; done
fi

if [[ ${#FAILED[@]} -gt 0 ]]; then
    echo "${RED}✘ Провалено (${#FAILED[@]}):${RESET}"
    for p in "${FAILED[@]}"; do echo "    • $p"; done

    echo
    echo "${RED}${BOLD}Детали падений:${RESET}"
    for i in "${!FAILED[@]}"; do
        echo
        echo "${RED}── ${FAILED[$i]} ──${RESET}"
        echo "${FAILED_DETAILS[$i]}"
    done
    exit 1
fi

echo
echo "${GREEN}${BOLD}Все тесты прошли успешно!${RESET}"
exit 0

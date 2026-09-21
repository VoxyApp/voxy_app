# media_service

`media_service` is a library for...

Профилирование производительности
```sh
CARGO_PROFILE_RELEASE_DEBUG=true cargo flamegraph --example sfu_client --deterministic -- --width=1920
```

Вывести список всех коммитов в ветке
```sh
git log --pretty=format:"%h - %ad - %B" --shortstat --date=short >> commits.log
```

Посчитать количество строк в проекте
```sh
cloc . --fullpath --not-match-d="(target|\.git)"
```

Вывести структуру проекта
```sh
tree -I 'target|.git' >> structure.log
```

Вывести изменения
```sh
git diff origin/strom-migrate >> changes.log
```


## Table of contents

- [media_service](#media_service)
- [Description](#description)
- [Features](#features)
- [Installation](#installation)
- [Examples](#examples)
- [Plans for Future](#plans-for-future)
- [Acknowledgments](#acknowledgments)
- [Contributing](#contributing)
- [License](#license)

## Description

- **feature**: feature description

## Features

- **feature**: enables...

## Installation

To include `media_service` in your project, add it to your dependencies. For example:

```toml
# Example for Cargo.toml (Rust)
[dependencies]
media_service = { version = "*", features = ["scylla", "redis"] }
```

## Examples

```rust
// code here
```

## Plans for future

- Implement something...

## Acknowledgments

## Contributing

Contributions are welcome! If you have suggestions for improvements or new features, feel free to open an issue or submit a pull request. I wrote this library for my own use, so it may not fit everyone's needs, but your input is appreciated!

## License

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.

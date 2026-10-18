use bytes::{Bytes, BytesMut};
use std::{fmt::Debug, path::Path};
use tokio::io::{AsyncRead, AsyncReadExt};
use tracing::debug;

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

pub async fn read_string(filename: impl AsRef<Path> + Debug) -> Result<String, std::io::Error> {
    debug!("Read file {:?}", &filename);

    let mut file = tokio::fs::File::open(filename).await?;
    let mut contents = String::new();
    file.read_to_string(&mut contents).await?;
    Ok(contents)
}

pub async fn read_bytes_vec(filename: impl AsRef<Path> + Debug) -> Result<Vec<u8>, std::io::Error> {
    debug!("Read file {:?}", &filename);

    let mut file = tokio::fs::File::open(filename).await?;

    let mut contents: Vec<u8> = Vec::new();

    file.read_to_end(&mut contents).await?;

    Ok(contents)
}

pub async fn read_bytes_exact<const N: usize>(
    filename: impl AsRef<Path> + Debug,
) -> Result<[u8; N], std::io::Error> {
    debug!("Read file {:?}", &filename);

    let mut file = tokio::fs::File::open(filename).await?;

    let mut buf = [0_u8; N];

    file.read_exact(&mut buf).await?;

    Ok(buf)
}

pub async fn read_bytes(filename: impl AsRef<Path> + Debug) -> Result<Bytes, std::io::Error> {
    debug!("Read file {:?}", &filename);

    let mut file = tokio::fs::File::open(filename).await?;

    let metadata = file.metadata().await?;

    let mut buf = BytesMut::with_capacity(metadata.len() as usize);

    file.read_buf(&mut buf).await?;

    Ok(buf.freeze())
}

/// Use this method when file is larger than 2MB
pub async fn read_bytes_large(filename: impl AsRef<Path> + Debug) -> Result<Bytes, std::io::Error> {
    debug!("Read file {:?}", &filename);

    let mut file = tokio::fs::File::open(filename).await?;
    let metadata = file.metadata().await?;
    let size = metadata.len() as usize;

    let mut buf = BytesMut::with_capacity(size);

    // Важно: читаем пока buf не заполнится полностью!
    while buf.len() < size {
        match file.read_buf(&mut buf).await {
            Ok(0) => break, // EOF
            Ok(_) => continue,
            Err(e) => return Err(e),
        }
    }

    if buf.len() != size {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            format!("Only read {} of {} bytes", buf.len(), size),
        ));
    }

    Ok(buf.freeze())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use tokio::{fs, io::AsyncWriteExt};

    // ==================== ВСПОМОГАТЕЛЬНЫЕ ФУНКЦИИ ====================

    async fn create_temp_file(content: &[u8]) -> NamedTempFile {
        let mut temp_file = NamedTempFile::new().unwrap();
        temp_file.write_all(content).unwrap();
        temp_file.flush().unwrap();
        temp_file
    }

    // ==================== ТЕСТЫ ДЛЯ read_string ====================

    #[tokio::test]
    async fn test_read_string_success() {
        let content = "Hello, World!\nThis is a test.";
        let temp_file = create_temp_file(content.as_bytes()).await;

        let result = read_string(temp_file.path()).await.unwrap();
        assert_eq!(result, content);
    }

    #[tokio::test]
    async fn test_read_string_empty_file() {
        let temp_file = create_temp_file(b"").await;

        let result = read_string(temp_file.path()).await.unwrap();
        assert_eq!(result, "");
    }

    #[tokio::test]
    async fn test_read_string_file_not_found() {
        let result = read_string("/tmp/nonexistent_file_12345").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_read_string_with_different_path_types() {
        let content = "Test with PathBuf";
        let temp_file = create_temp_file(content.as_bytes()).await;

        // Test with &Path
        let result1 = read_string(temp_file.path()).await.unwrap();

        // Test with PathBuf
        let result2 = read_string(temp_file.path().to_path_buf()).await.unwrap();

        // Test with String
        let result3 = read_string(temp_file.path().to_string_lossy().to_string())
            .await
            .unwrap();

        assert_eq!(result1, content);
        assert_eq!(result2, content);
        assert_eq!(result3, content);
    }

    #[tokio::test]
    async fn test_read_string_unicode() {
        let content = "Привет, мир! 🚀 こんにちは";
        let temp_file = create_temp_file(content.as_bytes()).await;

        let result = read_string(temp_file.path()).await.unwrap();
        assert_eq!(result, content);
    }

    // ==================== ТЕСТЫ ДЛЯ read_bytes_vec ====================

    #[tokio::test]
    async fn test_read_bytes_vec_success() {
        let data = b"Hello, World!";
        let temp_file = create_temp_file(data).await;

        let result = read_bytes_vec(temp_file.path()).await.unwrap();
        assert_eq!(result, data);
    }

    #[tokio::test]
    async fn test_read_bytes_vec_empty() {
        let temp_file = create_temp_file(b"").await;

        let result = read_bytes_vec(temp_file.path()).await.unwrap();
        assert!(result.is_empty());
    }

    #[tokio::test]
    async fn test_read_bytes_vec_binary_data() {
        // Создаем бинарные данные (PNG header example)
        let data = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR
        ];
        let temp_file = create_temp_file(&data).await;

        let result = read_bytes_vec(temp_file.path()).await.unwrap();
        assert_eq!(result, data);
    }

    #[tokio::test]
    async fn test_read_bytes_vec_large_file() {
        // Создаем файл размером 1MB
        let data = vec![0x42; 1024 * 1024];
        let temp_file = create_temp_file(&data).await;

        let result = read_bytes_vec(temp_file.path()).await.unwrap();
        assert_eq!(result.len(), 1024 * 1024);
        assert_eq!(result[0], 0x42);
        assert_eq!(result[result.len() - 1], 0x42);
    }

    // ==================== ТЕСТЫ ДЛЯ read_bytes (BytesMut версия) ====================

    #[tokio::test]
    async fn test_read_bytes_success() {
        let data = b"Hello, Bytes!";
        let temp_file = create_temp_file(data).await;

        let result = read_bytes(temp_file.path()).await.unwrap();
        assert_eq!(result.as_ref(), data);
        assert_eq!(result.len(), data.len());
    }

    #[tokio::test]
    async fn test_read_bytes_empty() {
        let temp_file = create_temp_file(b"").await;

        let result = read_bytes(temp_file.path()).await.unwrap();
        assert!(result.is_empty());
        assert_eq!(result.len(), 0);
    }

    #[tokio::test]
    async fn test_read_bytes_binary_data() {
        let data = vec![
            0x00, 0x01, 0x02, 0x03, 0xFF, 0xFE, 0xFD, 0xFC, 0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE,
            0xBA, 0xBE,
        ];
        let temp_file = create_temp_file(&data).await;

        let result = read_bytes(temp_file.path()).await.unwrap();
        assert_eq!(result.as_ref(), data.as_slice());
    }

    #[tokio::test]
    async fn test_read_bytes_exact_capacity() {
        // Проверяем, что BytesMut создается с правильной емкостью
        let data = vec![0xAB; 100];
        let temp_file = create_temp_file(&data).await;

        let result = read_bytes(temp_file.path()).await.unwrap();

        // Bytes не дает прямого доступа к capacity, но мы можем проверить длину
        assert_eq!(result.len(), 100);

        // Проверяем что все байты на месте
        assert_eq!(result.as_ref(), data.as_slice());
    }

    #[tokio::test]
    async fn test_read_bytes_large_file() {
        // Создаем временную директорию (авто-cleanup при drop)
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("large_file.bin");

        // Создаем файл через tokio (асинхронно)
        let data = vec![0xCD; 10 * 1024 * 1024]; // 10MB
        {
            let mut file = tokio::fs::File::create(&file_path).await.unwrap();
            file.write_all(&data).await.unwrap();
            file.sync_all().await.unwrap();
        }

        // Теперь читаем
        let result = read_bytes_large(&file_path).await.unwrap();

        // Проверяем
        assert_eq!(result.len(), data.len(), "Размер файла должен совпадать");
        assert_eq!(
            result.as_ref(),
            data.as_slice(),
            "Содержимое должно совпадать"
        );
    }

    // ==================== ТЕСТЫ НА СРАВНЕНИЕ ФУНКЦИЙ ====================

    #[tokio::test]
    async fn test_compare_all_read_functions() {
        let data = b"Test data for all functions";
        let temp_file = create_temp_file(data).await;
        let path = temp_file.path();

        // Все три функции должны прочитать одни и те же данные
        let string_result = read_string(path).await.unwrap();
        let vec_result = read_bytes_vec(path).await.unwrap();
        let bytes_result = read_bytes(path).await.unwrap();

        assert_eq!(string_result.as_bytes(), data);
        assert_eq!(vec_result, data);
        assert_eq!(bytes_result.as_ref(), data);
    }

    // ==================== ТЕСТЫ НА ОШИБКИ ====================

    #[tokio::test]
    async fn test_read_bytes_file_not_found() {
        let result = read_bytes("/tmp/nonexistent_bytes_file").await;
        assert!(result.is_err());

        if let Err(e) = result {
            assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        }
    }

    #[tokio::test]
    async fn test_read_bytes_permission_denied() {
        // Этот тест может не работать на Windows
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let temp_file = create_temp_file(b"secret").await;
            let path = temp_file.path();

            // Убираем права на чтение
            let mut perms = fs::metadata(path).await.unwrap().permissions();
            perms.set_mode(0o000);
            fs::set_permissions(path, perms).await.unwrap();

            let result = read_bytes(path).await;
            assert!(result.is_err());

            // Возвращаем права для cleanup
            let mut perms = fs::metadata(path).await.unwrap().permissions();
            perms.set_mode(0o644);
            fs::set_permissions(path, perms).await.unwrap();
        }
    }

    #[tokio::test]
    async fn test_read_bytes_symlink() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let data = b"symlink test";
            let temp_file = create_temp_file(data).await;
            let symlink_path = temp_file.path().with_extension("symlink");

            symlink(temp_file.path(), &symlink_path).unwrap();

            let result = read_bytes(&symlink_path).await.unwrap();
            assert_eq!(result.as_ref(), data);

            // Cleanup
            let _ = fs::remove_file(symlink_path).await;
        }
    }

    // ==================== ТЕСТЫ ПРОИЗВОДИТЕЛЬНОСТИ ====================

    #[tokio::test]
    async fn test_read_bytes_benchmark_small() {
        use lib_utils::time::Instant;

        let data = vec![0x42; 1024]; // 1KB
        let temp_file = create_temp_file(&data).await;

        let start = Instant::now();
        for _ in 0..100 {
            let _ = read_bytes(temp_file.path()).await.unwrap();
        }
        let duration = start.elapsed();

        println!("100 reads of 1KB file took: {:?}", duration);
        // Просто проверяем что не падает, конкретное время не проверяем
    }

    #[tokio::test]
    async fn test_bytes_frozen_properties() {
        let data = b"test freezing";
        let temp_file = create_temp_file(data).await;

        let bytes = read_bytes(temp_file.path()).await.unwrap();

        // Проверяем что Bytes работает как ожидается
        assert_eq!(bytes.as_ref(), data);

        // Bytes должен быть неизменяемым (это проверяется компилятором)
        // Следующая строка не скомпилируется:
        // bytes[0] = 0x00;

        // Клонирование Bytes должно быть дешевым (атомарный счетчик)
        let cloned = bytes.clone();
        assert_eq!(cloned.as_ref(), data);
    }
}

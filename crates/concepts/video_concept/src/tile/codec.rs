use crate::consts::{
    FAST_SKIP_444_NOVEL_THRESHOLD, TILE_PACKED_420_BYTES, TILE_RAW_420_BYTES, TILE_RAW_444_BYTES,
};
use crate::format::{TileMode, TileSubheader};
use crate::shadow::TileShadowBuffer;
use crate::tile::ycocg::{
    bgra_tile_to_ycocg_444, blit_420_slice_to_planes, blit_444_to_planes,
    downsample_444_to_420_in_place, pack_y5co4cg4_420, unpack_y5co4cg4_420,
};
use crate::tile::{EncodedTile, TileDecodeError, TileEncodeError, TileGrid, TileScratch};
use crate::types::{FrameId, MediaEpoch, Stride, TileCoord};

pub struct VoxyTileEncoder;

impl VoxyTileEncoder {
    /// Кодирует один тайл 32x16 в `scratch.compressed[..payload_len]` без аллокаций:
    /// 1. `Sub444` (если `!force_420`, прошла эвристика и LZ4 <= max_payload)
    /// 2. `Sub420` (LZ4 строго короче 768 Б и <= max_payload)
    /// 3. `Packed420` (ровно 448 Б, 0 LZ4 на декоде — если `prefer_packed` или `max_payload < 768`)
    /// 4. `Raw420` (ровно 768 Б, 0 LZ4 на декоде).
    #[allow(clippy::too_many_arguments)]
    pub fn encode_tile(
        frame_bgra: &[u8],
        stride: Stride,
        grid: TileGrid,
        coord: TileCoord,
        frame_id: FrameId,
        epoch: MediaEpoch,
        max_payload: usize,
        force_420: bool,
        prefer_packed: bool,
        scratch: &mut TileScratch,
    ) -> Result<EncodedTile, TileEncodeError> {
        if max_payload < TILE_PACKED_420_BYTES {
            return Err(TileEncodeError::MtuTooSmall {
                required: TILE_PACKED_420_BYTES,
                limit: max_payload,
            });
        }

        debug_assert!(grid.coord_to_index(coord).is_some());
        let s = stride.as_usize();
        debug_assert!(s >= grid.padded_width.as_usize() * 4);
        debug_assert!(frame_bgra.len() >= grid.padded_height.as_usize() * s);

        let novel = bgra_tile_to_ycocg_444(
            frame_bgra,
            s,
            coord.x.as_usize(),
            coord.y.as_usize(),
            scratch,
        );

        // 1. 4:4:4 + LZ4 (пропускаем на фото-тайлах для экономии CPU).
        if !force_420 && novel <= FAST_SKIP_444_NOVEL_THRESHOLD {
            if let Ok(len) = lz4_flex::block::compress_into_with_table(
                &scratch.raw_pack[..TILE_RAW_444_BYTES],
                &mut scratch.compressed,
                &mut scratch.lz4_table,
            ) && len <= max_payload
            {
                return Ok(EncodedTile {
                    subheader: TileSubheader {
                        frame_id,
                        epoch,
                        mode: TileMode::Sub444,
                        coord,
                    },
                    payload_len: len,
                });
            }
        }

        // 2. Переход в 4:2:0 на месте + LZ4.
        downsample_444_to_420_in_place(scratch);

        if let Ok(len) = lz4_flex::block::compress_into_with_table(
            &scratch.raw_pack[..TILE_RAW_420_BYTES],
            &mut scratch.compressed,
            &mut scratch.lz4_table,
        ) && len < TILE_RAW_420_BYTES
            && len <= max_payload
        {
            return Ok(EncodedTile {
                subheader: TileSubheader {
                    frame_id,
                    epoch,
                    mode: TileMode::Sub420,
                    coord,
                },
                payload_len: len,
            });
        }

        // 3. Несжимаемый тайл: Packed420 (448 Б, 2 тайла на датаграмму) либо Raw420 (768 Б).
        if prefer_packed || max_payload < TILE_RAW_420_BYTES {
            let src_420: &[u8; TILE_RAW_420_BYTES] =
                scratch.raw_pack[..TILE_RAW_420_BYTES].try_into().unwrap();
            let dst_packed: &mut [u8; TILE_PACKED_420_BYTES] = (&mut scratch.compressed
                [..TILE_PACKED_420_BYTES])
                .try_into()
                .unwrap();
            pack_y5co4cg4_420(src_420, dst_packed);

            return Ok(EncodedTile {
                subheader: TileSubheader {
                    frame_id,
                    epoch,
                    mode: TileMode::Packed420,
                    coord,
                },
                payload_len: TILE_PACKED_420_BYTES,
            });
        }

        scratch.compressed[..TILE_RAW_420_BYTES]
            .copy_from_slice(&scratch.raw_pack[..TILE_RAW_420_BYTES]);

        Ok(EncodedTile {
            subheader: TileSubheader {
                frame_id,
                epoch,
                mode: TileMode::Raw420,
                coord,
            },
            payload_len: TILE_RAW_420_BYTES,
        })
    }
}

pub struct VoxyTileDecoder;

impl VoxyTileDecoder {
    /// Распаковывает один тайл напрямую в `TileShadowBuffer` без аллокаций и паник.
    pub fn decode_tile(
        subheader: TileSubheader,
        payload: &[u8],
        shadow: &mut TileShadowBuffer,
        scratch: &mut TileScratch,
        now_ms: u64,
    ) -> Result<(), TileDecodeError> {
        let expected_epoch = shadow.active_epoch();
        if subheader.epoch != expected_epoch {
            return Err(TileDecodeError::EpochMismatch {
                expected: expected_epoch.as_u8(),
                actual: subheader.epoch.as_u8(),
            });
        }

        let Some(tile_idx) = shadow.grid.coord_to_index(subheader.coord) else {
            return Err(TileDecodeError::OutOfBounds(subheader.coord));
        };

        if !shadow.should_accept_tile(tile_idx, subheader.frame_id, now_ms) {
            return Ok(());
        }

        let origin =
            shadow.tile_origin_offset(subheader.coord.x.as_usize(), subheader.coord.y.as_usize());
        let stride = shadow.stride_bytes();

        match subheader.mode {
            TileMode::Raw420 => {
                if payload.len() != TILE_RAW_420_BYTES {
                    return Err(TileDecodeError::UnexpectedSize {
                        expected: TILE_RAW_420_BYTES,
                        actual: payload.len(),
                    });
                }
                blit_420_slice_to_planes(
                    payload,
                    &mut shadow.y_plane,
                    &mut shadow.co_plane,
                    &mut shadow.cg_plane,
                    stride,
                    origin,
                );
            }
            TileMode::Packed420 => {
                let packed: &[u8; TILE_PACKED_420_BYTES] =
                    payload
                        .try_into()
                        .map_err(|_| TileDecodeError::UnexpectedSize {
                            expected: TILE_PACKED_420_BYTES,
                            actual: payload.len(),
                        })?;
                let dst_420: &mut [u8; TILE_RAW_420_BYTES] = (&mut scratch.raw_pack
                    [..TILE_RAW_420_BYTES])
                    .try_into()
                    .unwrap();
                unpack_y5co4cg4_420(packed, dst_420);
                blit_420_slice_to_planes(
                    &scratch.raw_pack[..TILE_RAW_420_BYTES],
                    &mut shadow.y_plane,
                    &mut shadow.co_plane,
                    &mut shadow.cg_plane,
                    stride,
                    origin,
                );
            }
            TileMode::Sub444 => {
                let actual = lz4_flex::block::decompress_into(
                    payload,
                    &mut scratch.raw_pack[..TILE_RAW_444_BYTES],
                )
                .map_err(|_| TileDecodeError::InvalidLz4)?;
                if actual != TILE_RAW_444_BYTES {
                    return Err(TileDecodeError::UnexpectedSize {
                        expected: TILE_RAW_444_BYTES,
                        actual,
                    });
                }
                blit_444_to_planes(
                    scratch,
                    &mut shadow.y_plane,
                    &mut shadow.co_plane,
                    &mut shadow.cg_plane,
                    stride,
                    origin,
                );
            }
            TileMode::Sub420 => {
                let actual = lz4_flex::block::decompress_into(
                    payload,
                    &mut scratch.raw_pack[..TILE_RAW_420_BYTES],
                )
                .map_err(|_| TileDecodeError::InvalidLz4)?;
                if actual != TILE_RAW_420_BYTES {
                    return Err(TileDecodeError::UnexpectedSize {
                        expected: TILE_RAW_420_BYTES,
                        actual,
                    });
                }
                blit_420_slice_to_planes(
                    &scratch.raw_pack[..TILE_RAW_420_BYTES],
                    &mut shadow.y_plane,
                    &mut shadow.co_plane,
                    &mut shadow.cg_plane,
                    stride,
                    origin,
                );
            }
        }

        shadow.mark_updated(tile_idx, subheader.frame_id, now_ms);
        Ok(())
    }
}

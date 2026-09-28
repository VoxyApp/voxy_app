CREATE EXTENSION IF NOT EXISTS btree_gin;

-- ============================================
-- 1. Автоматически ставит updated_at = now() и updated_by = <переданный>
--    на каждый UPDATE. Если в UPDATE не передан updated_by — не трогаем.
-- ============================================
CREATE OR REPLACE FUNCTION set_updated_at()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = now();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION set_created_at()
RETURNS TRIGGER AS $$
BEGIN
    NEW.created_at = now();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

-- ============================================
-- 2. Защита created_at: никогда не меняется после INSERT
-- ============================================
CREATE OR REPLACE FUNCTION protect_created_at()
RETURNS TRIGGER AS $$
BEGIN
    NEW.created_at = OLD.created_at;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

-- ============================================
-- 3. Защита created_by: никогда не меняется после INSERT
-- ============================================
CREATE OR REPLACE FUNCTION protect_created_by()
RETURNS TRIGGER AS $$
BEGIN
    NEW.created_by = OLD.created_by;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

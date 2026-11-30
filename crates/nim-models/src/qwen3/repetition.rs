pub fn repeated(tokens: &[u32]) -> Option<usize> {
    for width in 1..=8 {
        let count = if width == 1 { 16 } else { 8 };
        let length = width * count;

        if tokens.len() < length {
            continue;
        }

        let tail = &tokens[tokens.len() - length..];
        let first = &tail[..width];

        if tail.chunks_exact(width).all(|chunk| chunk == first) {
            return Some(length - width);
        }
    }

    None
}

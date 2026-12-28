//! Bounded single-range planning for the phone-only recording reader.
pub(crate) const CHUNK: u64 = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Span { pub start: u64, pub end: u64 }

impl Span {
    pub fn len(&self) -> u64 { self.end - self.start + 1 }
    pub fn content_range(&self, size: u64) -> String {
        format!("bytes {}-{}/{size}", self.start, self.end)
    }
}

fn integer(value: &str) -> Option<u64> {
    if value.is_empty() || value.len() > 20 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// Returns an inclusive span for a Range request. Missing Range is not
/// a partial request; the caller must handle it separately.
pub(crate) fn plan(size: u64, header: Option<&str>) -> Option<Span> {
    let last = size.checked_sub(1)?;
    let (start, requested_end) = match header {
        None => return None,
        Some(header) => {
            let (begin, end) = header.strip_prefix("bytes=")?.split_once('-')?;
            if begin.is_empty() {
                let suffix = integer(end)?;
                if suffix == 0 { return None }
                // Keep the EOF end of a suffix request, even if enormous.
                (size.saturating_sub(suffix.min(CHUNK)), last)
            } else {
                let start = integer(begin)?;
                let end = if end.is_empty() { last } else { integer(end)?.min(last) };
                (start, end)
            }
        }
    };
    if start > requested_end { return None }
    Some(Span { start, end: requested_end.min(start.saturating_add(CHUNK - 1)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_and_forward_seeks_are_bounded() {
        let size = CHUNK * 10;
        assert!(plan(size,None).is_none()); assert_eq!(plan(size,Some("bytes=0-")),Some(Span {start:0,end:CHUNK-1}));
        let s=plan(size,Some("bytes=2097152-")).unwrap();
        assert_eq!(s.len(),CHUNK);
        assert_eq!(s.content_range(size),"bytes 2097152-4194303/20971520");
        assert_eq!(plan(20,Some("bytes=12-99")),Some(Span {start:12,end:19}));
    }
    #[test]
    fn suffix_reads_keep_the_end() {
        assert_eq!(plan(20,Some("bytes=-5")),Some(Span {start:15,end:19}));
        assert_eq!(plan(20,Some("bytes=-100")),Some(Span {start:0,end:19}));
        assert_eq!(plan(CHUNK*3,Some("bytes=-999999999")),Some(Span {start:CHUNK*2,end:CHUNK*3-1}));
    }
    #[test]
    fn invalid_or_multiple_ranges_fail_closed() {
        for h in ["bytes=0-1,2-3","bytes=21-","bytes=-0","bytes=10-9","bytes=+1-2","bytes=0- 2","bytes=-","rows=0-2","bytes=28446744073709551616-"] {
            assert!(plan(20,Some(h)).is_none(),"{h}");
        }
        assert!(plan(0,None).is_none());assert!(plan(u64::MAX,Some("bytes=18446744073709551616-")).is_none());
        assert_eq!(plan(u64::MAX,Some("bytes=18446744073709551613-")).unwrap().len(),2);
    }
}

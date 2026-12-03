const ACCESS_SUFFIX: &[u8] = b"-phoenix-app-access";

pub fn experiment_offsets(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    bytes.windows(7 + ACCESS_SUFFIX.len()).enumerate().filter_map(|(offset, name)| {
        (name[7..] == *ACCESS_SUFFIX
            && name[4] == b'-'
            && name[..4].iter().all(u8::is_ascii_digit)
            && name[5..7].iter().all(u8::is_ascii_digit))
        .then_some(offset)
    })
}
pub const MAX_EVALUATORS: usize = 2;
pub const RETURN_TRUE: [u8; 8] = [0x20, 0x00, 0x80, 0x52, 0xc0, 0x03, 0x5f, 0xd6];

pub fn decode_address_reference(words: &[[u8; 4]], index: usize, base: u64) -> Option<u64> {
    let word = u32::from_le_bytes(*words.get(index)?);
    if word & 0x9f00_0000 != 0x9000_0000 {
        return None;
    }
    let register = word & 31;
    let immediate = ((((word >> 5) & 0x7ffff) << 2) | ((word >> 29) & 3)) as i32;
    let immediate = i64::from(immediate << 11 >> 11);
    let page = ((base + index as u64 * 4) & !0xfff).wrapping_add((immediate << 12) as u64);
    words[index + 1..].iter().take(4).find_map(|add| {
        let add = u32::from_le_bytes(*add);
        (add & 0xffc0_0000 == 0x9100_0000 && (add >> 5) & 31 == register).then(|| page + u64::from((add >> 10) & 0xfff))
    })
}

fn decode_fallthrough_guard(words: &[[u8; 4]]) -> Option<Vec<u32>> {
    let prefix = words.get(..words.len().min(20))?;
    let end = prefix.windows(4).position(|tail| {
        let load = u32::from_le_bytes(tail[0]);
        let branch = u32::from_le_bytes(tail[1]);
        (load & 0xffc0_0000 == 0x3940_0000 || load & 0xffe0_0c00 == 0x3860_0800)
            && branch & 0xfff8_001f == 0x3600_0000 | (load & 31)
            && (branch >> 5) & 0x3fff == 3
            && u32::from_le_bytes(tail[2]) == 0x5280_0040
            && u32::from_le_bytes(tail[3]) == 0xd65f_03c0
    })? + 4;
    let signature = prefix.get(2..end)?;
    let checks = signature
        .windows(2)
        .enumerate()
        .filter(|(index, check)| {
            let compare = u32::from_le_bytes(check[0]);
            let branch = u32::from_le_bytes(check[1]);
            (compare & 0xffff_fc1f == 0xf100_081f || compare & 0xffff_fc1f == 0xb100_041f)
                && branch & 0xff00_001f == 0x5400_0000
                && 2 + index + 1 + ((branch >> 5) & 0x7ffff) as usize == end - 2
        })
        .count();
    (checks == 2).then(|| signature.iter().map(|word| u32::from_le_bytes(*word)).collect())
}

const PATCHED_WORDS: usize = RETURN_TRUE.len() / 4;
const RETURN_NONE: [u32; 2] = [0x5280_0040, 0xd65f_03c0];

struct Encoding {
    mask: u32,
    value: u32,
}

impl Encoding {
    fn matches(&self, word: u32) -> bool {
        word & self.mask == self.value
    }
}

const STACK_ALLOCATE: Encoding = Encoding {
    mask: 0xff80_03ff,
    value: 0xd100_03ff,
};
const FRAME_PAIR_STORE: Encoding = Encoding {
    mask: 0xffc0_7fff,
    value: 0xa980_7bfd,
};
const BRANCH_CONDITIONAL: Encoding = Encoding {
    mask: 0xff00_0010,
    value: 0x5400_0000,
};
const COMPARE_AND_BRANCH: Encoding = Encoding {
    mask: 0x7e00_0000,
    value: 0x3400_0000,
};
const TEST_AND_BRANCH: Encoding = Encoding {
    mask: 0x7e00_0000,
    value: 0x3600_0000,
};
const IMMEDIATE_SHIFT: u32 = 5;
const WIDE_OFFSET_BITS: u32 = 19;
const NARROW_OFFSET_BITS: u32 = 14;

fn opens_frame(word: u32) -> bool {
    STACK_ALLOCATE.matches(word) || FRAME_PAIR_STORE.matches(word)
}

fn branch_offset(word: u32, bits: u32) -> (i64, u32) {
    let field = (1 << bits) - 1;
    let raw = (word >> IMMEDIATE_SHIFT) & field;
    let unused = u32::BITS - bits;
    let offset = i64::from(((raw << unused) as i32) >> unused);
    (offset, word & !(field << IMMEDIATE_SHIFT))
}

fn conditional_branch(word: u32) -> Option<(i64, u32)> {
    if BRANCH_CONDITIONAL.matches(word) || COMPARE_AND_BRANCH.matches(word) {
        return Some(branch_offset(word, WIDE_OFFSET_BITS));
    }
    TEST_AND_BRANCH.matches(word).then(|| branch_offset(word, NARROW_OFFSET_BITS))
}

fn decode_early_return_guard(words: &[[u8; 4]]) -> Option<Vec<u32>> {
    let words: Vec<u32> = words.iter().map(|word| u32::from_le_bytes(*word)).collect();
    let end = words.iter().take(24).position(|word| opens_frame(*word))?;
    let mut target = None;
    let mut branches = 0;
    let mut signature = Vec::with_capacity(end);
    for (index, word) in words[..end].iter().enumerate().skip(PATCHED_WORDS) {
        let Some((offset, masked)) = conditional_branch(*word) else {
            signature.push(*word);
            continue;
        };
        let destination = index as i64 + offset;
        if *target.get_or_insert(destination) != destination {
            return None;
        }
        branches += 1;
        signature.push(masked);
    }
    let target = usize::try_from(target?).ok()?;
    let returns_none = words.get(target..target + 2) == Some(&RETURN_NONE[..]);
    (branches >= 2 && returns_none).then_some(signature)
}

fn decode_guard(words: &[[u8; 4]]) -> Option<Vec<u32>> {
    decode_fallthrough_guard(words).or_else(|| decode_early_return_guard(words))
}

pub fn evaluators(text: &[u8], base: u64, starts: &[u64], descriptors: &[u64]) -> Result<Vec<u64>, String> {
    let words = text.as_chunks::<4>().0;
    let mut candidates = Vec::new();
    for (index, start) in starts.iter().enumerate() {
        let Some(offset) = start.checked_sub(base).and_then(|offset| usize::try_from(offset / 4).ok()) else {
            continue;
        };
        let end = starts.get(index + 1).copied().unwrap_or(base + text.len() as u64);
        let Some(length) = end.checked_sub(*start).and_then(|length| usize::try_from(length / 4).ok()) else {
            continue;
        };
        let Some(body) = words.get(offset..offset.saturating_add(length)) else {
            continue;
        };
        let Some(signature) = decode_guard(body) else { continue };
        let anchored = (0..body.len())
            .any(|instruction| decode_address_reference(body, instruction, *start).is_some_and(|target| descriptors.contains(&target)));
        candidates.push((*start, signature, anchored));
    }
    let anchored: Vec<_> = candidates.iter().filter(|(_, _, anchored)| *anchored).collect();
    let Some((_, signature, _)) = anchored.first() else {
        return Err("Phoenix access experiment has no validated evaluator".into());
    };
    if anchored.iter().any(|(_, other, _)| other != signature) {
        return Err("Phoenix access experiment has conflicting evaluator guards".into());
    }
    let found: Vec<u64> = candidates
        .iter()
        .filter(|(_, other, _)| other == signature)
        .map(|(start, _, _)| *start)
        .collect();
    if !(1..=MAX_EVALUATORS).contains(&found.len()) {
        return Err(format!(
            "Phoenix access gate has {} validated evaluators; expected 1 to {MAX_EVALUATORS}",
            found.len()
        ));
    }
    Ok(found)
}

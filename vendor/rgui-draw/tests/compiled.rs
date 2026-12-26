use rgui_core::{Color, Rect};
use rgui_draw::{font::Font, Canvas};
use rgui_fontc::{charset, compile, Options};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Count;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
thread_local! { static TRACK: Cell<bool> = const { Cell::new(false) }; }
#[global_allocator]
static ALLOCATOR: Count = Count;
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if TRACK.try_with(|v| v.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}
const SOURCE: &[u8] = include_bytes!("../../../assets/Quicksand-Regular.ttf");
fn sample() -> Vec<u8> {
    let mut options = Options {
        sizes: vec![16, 12],
        chars: charset("latin1").unwrap(),
        alpha: 4,
        replacement: '?',
        kerning: true,
    };
    options.chars.extend("¿¡€ñÁ".chars());
    compile(SOURCE, &options).unwrap()
}
#[test]
fn deterministic_lookup_measure_and_kern() {
    let data = sample();
    assert_eq!(data, sample());
    let font = Font::from_bytes(&data).unwrap();
    assert_eq!(font.sizes().collect::<Vec<_>>(), [12, 16]);
    let s = font.strike(16).unwrap();
    assert!(font.strike(13).is_none());
    assert!(s.measure("Información").0 > s.measure("Info").0);
    assert_eq!(s.measure("A\nA").1, 2 * s.line_height() as u32);
    assert_eq!(s.measure("😀"), s.measure("?"));
    let mut a = [0; 64 * 32 * 4];
    let mut b = a;
    Canvas::new(&mut a, 64, 32)
        .unwrap()
        .draw_text(&s, "😀", 1, 20, Color::rgb(255, 255, 255));
    Canvas::new(&mut b, 64, 32)
        .unwrap()
        .draw_text(&s, "?", 1, 20, Color::rgb(255, 255, 255));
    assert_eq!(a, b);
    assert!(s.measure("AV").0 <= s.measure("A V").0);
    let (left, top, right, bottom) = s.ink_bounds("A").unwrap();
    assert!(right > left && bottom > top);
    assert!(s.ink_bounds(" ").is_none());
    let single = s.ink_bounds("A").unwrap();
    let multiple = s.ink_bounds("A\nA").unwrap();
    assert!(multiple.3 - multiple.1 > single.3 - single.1);
}
#[test]
fn invalid_bytes_do_not_panic() {
    let data = sample();
    for len in 0..data.len() {
        assert!(Font::from_bytes(&data[..len]).is_err());
    }
    let mut corrupt = data.clone();
    corrupt[24 + 4..24 + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Font::from_bytes(&corrupt).is_err());
    let mut corrupt = data.clone();
    let glyph_offset = u32::from_le_bytes(corrupt[48..52].try_into().unwrap()) as usize;
    corrupt[glyph_offset + 4..glyph_offset + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Font::from_bytes(&corrupt).is_err());
    let mut corrupt = data.clone();
    corrupt[8] = 1;
    assert!(Font::from_bytes(&corrupt).is_err());
}
#[test]
fn sparse_kerning_changes_advance() {
    let options = Options {
        sizes: vec![16],
        chars: charset("ascii").unwrap(),
        alpha: 4,
        replacement: '?',
        kerning: false,
    };
    let mut data = compile(SOURCE, &options).unwrap();
    let plain = Font::from_bytes(&data)
        .unwrap()
        .strike(16)
        .unwrap()
        .measure("AV")
        .0;
    let bitmap = u32::from_le_bytes(data[28..32].try_into().unwrap()) as usize;
    data.splice(
        bitmap..bitmap,
        [b'A', 0, 0, 0, b'V', 0, 0, 0, 0x80, 0xff, 0, 0],
    );
    data[28..32].copy_from_slice(&((bitmap + 12) as u32).to_le_bytes());
    data[44..48].copy_from_slice(&1u32.to_le_bytes());
    let len = data.len() as u32;
    data[16..20].copy_from_slice(&len.to_le_bytes());
    let kerned = Font::from_bytes(&data)
        .unwrap()
        .strike(16)
        .unwrap()
        .measure("AV")
        .0;
    assert_eq!(kerned + 2, plain);
}
#[test]
fn all_coverage_depths_render_and_unsupported_input_fails() {
    let mut options = Options {
        sizes: vec![14],
        chars: charset("ascii").unwrap(),
        alpha: 1,
        replacement: '?',
        kerning: false,
    };
    assert!(compile(b"not a font", &options).is_err());
    for depth in [1, 4, 8] {
        options.alpha = depth;
        let bytes = compile(SOURCE, &options).unwrap();
        let font = Font::from_bytes(&bytes).unwrap();
        let mut pixels = [0; 32 * 32 * 4];
        Canvas::new(&mut pixels, 32, 32).unwrap().draw_text(
            &font.strike(14).unwrap(),
            "A",
            0,
            16,
            Color::rgb(255, 255, 255),
        );
        assert!(pixels.iter().any(|v| *v != 0));
    }
}
#[test]
fn negative_bearing_and_integer_blend() {
    let options = Options {
        sizes: vec![16],
        chars: charset("ascii").unwrap(),
        alpha: 8,
        replacement: '?',
        kerning: false,
    };
    let mut bytes = compile(SOURCE, &options).unwrap();
    let glyphs = u32::from_le_bytes(bytes[48..52].try_into().unwrap()) as usize;
    let a = glyphs + (b'A' - b' ') as usize * 24;
    bytes[a + 12..a + 14].copy_from_slice(&(-3i16).to_le_bytes());
    let font = Font::from_bytes(&bytes).unwrap();
    let mut pixels = [0u8; 32 * 32 * 4];
    for p in pixels.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[20, 40, 60, 255]);
    }
    let mut canvas = Canvas::new(&mut pixels, 32, 32).unwrap();
    canvas.clip(Rect::new(0, 0, 10, 32));
    canvas.draw_text(
        &font.strike(16).unwrap(),
        "A",
        2,
        20,
        Color::rgba(200, 100, 50, 128),
    );
    let bitmap = u32::from_le_bytes(bytes[28..32].try_into().unwrap()) as usize
        + u32::from_le_bytes(bytes[a + 4..a + 8].try_into().unwrap()) as usize;
    let width = u16::from_le_bytes(bytes[a + 8..a + 10].try_into().unwrap()) as usize;
    let height = u16::from_le_bytes(bytes[a + 10..a + 12].try_into().unwrap()) as usize;
    let top = i16::from_le_bytes(bytes[a + 14..a + 16].try_into().unwrap()) as i32;
    let mut checked = false;
    for row in 0..height {
        for col in 1..width {
            let x = col as i32 - 1;
            let y = 20 - top + row as i32;
            if !(0..10).contains(&x) || !(0..32).contains(&y) {
                continue;
            }
            let coverage = u32::from(bytes[bitmap + row * width + col]);
            if coverage == 0 || coverage == 255 {
                continue;
            }
            let a = (coverage * 128 + 127) / 255;
            let p = &pixels[(y as usize * 32 + x as usize) * 4..][..4];
            let expected = ((50 * a + 20 * (255 - a) + 127) / 255) as u8;
            assert_eq!(p[0], expected);
            assert_eq!(p[3], 255);
            checked = true;
            break;
        }
        if checked {
            break;
        }
    }
    assert!(checked);
    assert_eq!(&pixels[31 * 4..32 * 4], &[20, 40, 60, 255]);
}
#[test]
fn clips_blends_and_renders_without_allocating() {
    let data = sample();
    let font = Font::from_bytes(&data).unwrap();
    let s = font.strike(16).unwrap();
    let mut pixels = [0u8; 64 * 32 * 4];
    let mut canvas = Canvas::new(&mut pixels, 64, 32).unwrap();
    canvas.clip(Rect::new(1, 1, 40, 25));
    ALLOCS.store(0, Ordering::Relaxed);
    TRACK.with(|v| v.set(true));
    for _ in 0..256 {
        canvas.draw_text(&s, "Áño\n¡Sí!", -2, 18, Color::rgba(230, 120, 40, 180));
        let _ = s.measure("AV español");
    }
    TRACK.with(|v| v.set(false));
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0);
    assert_eq!(&pixels[..4], &[0; 4]);
    assert!(pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] > 0 && p[3] < 255));
    for p in pixels.as_chunks::<4>().0 {
        assert!(p[..3].iter().all(|v| *v <= p[3]));
    }
}

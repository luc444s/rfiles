use super::*;
use crate::theme::Theme;
    #[test]
    fn compiled_file_shape_renders_body_fold_and_transparency() {
        let mut bytes = vec![0; 80 * 92 * 4];
        let mut canvas = Canvas::new(&mut bytes, 80, 92).unwrap();
        canvas.fill(Rect::new(0, 0, 80, 92), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 80, 92),
            scale: 1,
            palette: Theme::Porcelain.palette(),
        };
        crate::file_icons::draw(
            &mut painter,
            0,
            0,
            92,
            crate::file_icons::FileIconKind::Generic,
            false,
            false,
        );
        let pixel = |x: usize, y: usize| {
            let p = (y * 80 + x) * 4;
            [bytes[p + 2], bytes[p + 1], bytes[p]]
        };
        assert_eq!(pixel(0, 0), [255, 255, 255]);
        assert_eq!(pixel(25, 50), [182, 192, 206]);
        assert!(pixel(60, 16)[0] > pixel(25, 50)[0]);
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn renders_repeated_grid_icons_without_svg_parsing() {
        let mut bytes = vec![0; 800 * 800 * 4];
        let mut canvas = Canvas::new(&mut bytes, 800, 800).unwrap();
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 400, 400),
            scale: 2,
            palette: Theme::Porcelain.palette(),
        };
        for row in 0..5 {
            for col in 0..5 {
                crate::file_icons::draw(
                    &mut painter,
                    col * 72,
                    row * 72,
                    64,
                    crate::file_icons::FileIconKind::Pdf,
                    false,
                    false,
                );
            }
        }
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[2] != 0));
    }

    #[test]
    fn renders_compiled_folder_icons() {
        let kinds = [
            PlaceKind::Desktop,
            PlaceKind::Documents,
            PlaceKind::Downloads,
            PlaceKind::Pictures,
            PlaceKind::Music,
            PlaceKind::Videos,
        ];
        let mut bytes = vec![0; 192 * 128 * 4];
        let mut canvas = Canvas::new(&mut bytes, 192, 128).unwrap();
        canvas.fill(Rect::new(0, 0, 192, 128), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 192, 128),
            scale: 1,
            palette: Theme::Porcelain.palette(),
        };
        for (index, kind) in kinds.into_iter().enumerate() {
            let x = (index % 3) as i32 * 64;
            let y = (index / 3) as i32 * 64;
            assert!(crate::folder_icons::draw(&mut painter, x, y, 64, kind));
        }
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[2] != 255));
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn renders_windows11_this_pc_sidebar_icon() {
        let mut bytes = vec![0; 128 * 128 * 4];
        let mut canvas = Canvas::new(&mut bytes, 128, 128).unwrap();
        canvas.fill(Rect::new(0, 0, 128, 128), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 16, 16),
            scale: 8,
            palette: Theme::Porcelain.palette(),
        };
        draw_side_icon(&mut painter, 0, 0, PlaceKind::ThisPc);
        let pixels: Vec<[u8; 3]> = bytes
            .chunks_exact(4)
            .map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect();
        assert!(pixels.contains(&[68, 211, 235]));
        assert!(pixels.contains(&[150, 161, 171]));
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn renders_every_compiled_file_icon() {
        use crate::file_icons::FileIconKind as Kind;
        let kinds = [
            Kind::Archive,
            Kind::Code,
            Kind::Config,
            Kind::Doc,
            Kind::Docx,
            Kind::Generic,
            Kind::Pdf,
            Kind::Ppt,
            Kind::Pptx,
            Kind::Txt,
            Kind::Xls,
            Kind::Xlsx,
        ];
        let mut bytes = vec![0; 320 * 276 * 4];
        let mut canvas = Canvas::new(&mut bytes, 320, 276).unwrap();
        canvas.fill(Rect::new(0, 0, 320, 276), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 320, 276),
            scale: 1,
            palette: Theme::Porcelain.palette(),
        };
        for (index, kind) in kinds.into_iter().enumerate() {
            crate::file_icons::draw(
                &mut painter,
                (index % 4) as i32 * 80,
                (index / 4) as i32 * 92,
                92,
                kind,
                false,
                false,
            );
        }
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[0] != 255));
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

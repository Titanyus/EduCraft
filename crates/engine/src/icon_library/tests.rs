use super::*;
use std::io::Write;
use zip::write::SimpleFileOptions;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct TestFolder(std::path::PathBuf);

impl TestFolder {
    fn new(name: &str) -> std::io::Result<Self> {
        let folder = std::env::temp_dir().join(format!("educraft-{name}-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Previews"))?;
        Ok(Self(folder))
    }

    fn archive(&self, name: &str, entries: &[(&str, &[u8])]) -> Result<String, Box<dyn std::error::Error>> {
        let path = self.0.join(name);
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&path)?);
        for (entry, data) in entries {
            archive.start_file(*entry, SimpleFileOptions::default())?;
            archive.write_all(data)?;
        }
        archive.finish()?;
        Ok(path.to_str().ok_or("expected a Unicode temp directory")?.to_owned())
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn picture(color: [u8; 4]) -> Vec<u8> {
    deckcraft_render::Image { width: 2, height: 2, pixels: color.repeat(4) }.to_png()
}

#[test]
fn icon_package_searches_metadata_and_groups_present_variants() -> TestResult {
    let folder = TestFolder::new("icon-metadata")?;
    let png = picture([19, 50, 182, 255]);
    let path = folder.archive("7.wcap", &[
        ("asset.xml", br#"<assetPackage><description langCode="en"><shortTitle>Weather</shortTitle></description><description langCode="de"><shortTitle>Das Wetter</shortTitle></description></assetPackage>"#),
        ("resources/nature/category_v2.xml", br#"<category name_de="Natur"><cliparts><clipart file="cloud.png" name_de="Wolke" tags_de="Regen" description_de="Blauer Himmel"/><clipart file="missing.png" name_de="Fehlt"/></cliparts></category>"#),
        ("resources/nature/colored/cloud.png", &png),
        ("resources/nature/contour/cloud.png", &png),
    ])?;
    let package = Package::load(&path)?;
    assert_eq!(package.title, "Das Wetter");
    assert_eq!(package.icons.len(), 1);
    let icon = &package.icons[0];
    assert!(Query::new("NATUR wetter himmel").rank(icon).is_some());
    assert!(Query::new("wolke schnee").rank(icon).is_none());
    assert!(Query::new("wolke").rank(icon) < Query::new("regen").rank(icon), "a name beats a keyword");
    assert!(icon.variants.contains_key(&Variant::Color));
    assert!(icon.variants.contains_key(&Variant::Outline));
    assert!(package.image(0, Variant::BlackWhite).is_err());
    assert_eq!(package.image(0, Variant::Outline)?.1, png);
    Ok(())
}

#[test]
fn thumbnails_come_from_the_previews_folder_and_fall_back_to_the_picture() -> TestResult {
    let folder = TestFolder::new("icon-previews")?;
    let entry = "resources/nature/colored/cloud.png";
    let (full, small) = ([19, 50, 182, 255], [200, 30, 20, 255]);
    let path = folder.archive("7.wcap", &[(entry, &picture(full))])?;
    let shown = || package_thumbnail(&path, entry).map(|image| image.get_pixel(0, 0).0);
    assert_eq!(shown()?, full, "no preview archive");
    folder.archive("Previews/7.wcap-preview", &[("resources/nature/colored/cloud.jpg", &picture(small))])?;
    assert_eq!(shown()?, small);
    folder.archive("Previews/7.wcap-preview", &[("resources/nature/colored/sun.jpg", &picture(small))])?;
    assert_eq!(shown()?, full, "a preview archive without this picture");
    Ok(())
}

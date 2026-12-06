use astral_tools::create::{TEMPLATES, files};
use astral_tools::plugin_tests::run_folder;

#[test]
fn every_template_passes_its_own_tests() {
    for template in &TEMPLATES {
        let folder = std::env::temp_dir().join(format!(
            "astral-template-{}-{}",
            template.name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        for (path, contents) in files(
            template,
            "astral.sample-plugin",
            "sample-plugin",
            "Sample Plugin",
            "adrian",
        ) {
            let target = folder.join(path);
            std::fs::create_dir_all(target.parent().expect("parent")).expect("folder");
            std::fs::write(target, contents).expect("write");
        }
        let result = run_folder(&folder);
        std::fs::remove_dir_all(&folder).expect("cleanup");
        assert_eq!(result, Ok(1), "{} template", template.name);
    }
}

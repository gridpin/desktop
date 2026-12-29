//! The page about the health of a table (gridpin-pro `audit`): rows that name one address, rows without an answer and
//! why, the verdicts of the fields, where the answers are. One HTML file that opens without a network, in the folder
//! of the run; the window opens it in the browser.

use crate::pro::{self, Arg};
use crate::run::{self, Job};
use crate::table::Table;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// The page of a run: `<jobs>/<key>.report/report.html`.
pub fn page_of(data: &Path, key: &str) -> PathBuf {
    run::jobs_folder(data)
        .join(format!("{key}.report"))
        .join("report.html")
}

/// Write the page of a run, from the same address texts the window geocoded. `started` gets the child, so that the
/// caller can stop it.
pub fn make(
    data: &Path,
    sheet: &Path,
    job: &Job,
    table: &Table,
    started: impl FnOnce(std::process::Child) -> std::process::Child,
) -> Result<PathBuf> {
    let page = page_of(data, &job.key);
    let dir = page.parent().expect("a page has a folder");
    std::fs::create_dir_all(dir)?;
    let input = dir.join("input.csv");
    crate::review::write_input(table, &job.columns, &input)?;
    let args = [
        Arg::Word("audit"),
        Arg::Path(sheet),
        Arg::Path(&input),
        Arg::Word("-o"),
        Arg::Path(&page),
        Arg::Word("--column"),
        Arg::Word("address"),
    ];
    crate::review::wait(started(pro::spawn(data, &args)?), "write the report")?;
    let _ = std::fs::remove_file(&input);
    std::fs::write(
        &page,
        with_name(&std::fs::read_to_string(&page)?, &job.name),
    )?;
    Ok(page)
}

/// gridpin-pro names the page after the copy it read; the person knows the table by its own name.
pub fn with_name(page: &str, name: &str) -> String {
    let name = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    page.replace(
        "GridPin audit: input.csv",
        &format!("GridPin audit: {name}"),
    )
}

/// The map of the window in place of the points in an empty frame that gridpin-pro draws. `picture` is the data address
/// of a PNG made by the window; nothing else goes into the page.
pub fn with_map(page: &str, picture: &str, none: usize) -> Option<String> {
    let body = picture.strip_prefix("data:image/png;base64,")?;
    if body.is_empty()
        || !body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
    {
        return None;
    }
    let from = page.find("<svg class=\"map\"")?;
    let to = from + page[from..].find("</p>")? + "</p>".len();
    let without = match none {
        0 => String::new(),
        1 => " 1 row without a point is not on the map.".into(),
        n => format!(" {n} rows without a point are not on the map."),
    };
    Some(format!(
        "{}<img alt=\"Map of the rows\" style=\"display:block;width:100%;border:1px solid #e1e5ea;border-radius:8px\" \
         src=\"{picture}\"><p class=\"small\">Green: found. Orange: to check.{without} Streets and towns from the \
         country file; outlines and main roads: Natural Earth.</p>{}",
        &page[..from],
        &page[to..]
    ))
}

pub fn add_map(page: &Path, picture: &str, none: usize) -> Result<()> {
    if let Some(with) = with_map(&std::fs::read_to_string(page)?, picture, none) {
        std::fs::write(page, with)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_takes_the_place_of_the_empty_frame_and_only_a_png_goes_in() {
        let page = "<h2>Where</h2><svg class=\"map\" a><circle/></svg><p class=\"small\">no base map</p></section><p>x</p>";
        let p = with_map(page, "data:image/png;base64,iVBOR/+=", 19).unwrap();
        assert!(
            p.starts_with("<h2>Where</h2><img ") && p.ends_with("</p></section><p>x</p>"),
            "{p}"
        );
        assert!(
            p.contains("19 rows without a point are not")
                && !p.contains("no base map")
                && !p.contains("<svg")
        );
        assert!(!with_map(page, "data:image/png;base64,iVBOR", 0)
            .unwrap()
            .contains("without a point"));
        for bad in [
            "data:image/png;base64,",
            "data:image/png;base64,a\"><script>",
            "https://x/y.png",
            "",
        ] {
            assert!(with_map(page, bad, 0).is_none(), "{bad}");
        }
        assert!(with_map("<p>no frame</p>", "data:image/png;base64,iVBOR", 0).is_none());
    }

    #[test]
    fn the_page_is_named_after_the_table_of_the_person() {
        let page = "<title>GridPin audit: input.csv</title><h1>GridPin audit: input.csv</h1>";
        assert_eq!(
            with_name(page, "shops <b> & co.xlsx"),
            "<title>GridPin audit: shops &lt;b&gt; &amp; co.xlsx</title><h1>GridPin audit: shops &lt;b&gt; &amp; co.xlsx</h1>"
        );
    }

    #[test]
    fn the_page_of_a_run_lies_in_its_own_folder_beside_the_run() {
        let p = page_of(Path::new("/d"), "07e3");
        assert!(p.ends_with("07e3.report/report.html"), "{}", p.display());
        assert_eq!(
            p.parent().unwrap().parent().unwrap(),
            run::jobs_folder(Path::new("/d"))
        );
    }
}

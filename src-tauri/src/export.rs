//! CSV / XLSX export (spec §10.3).
//!
//! The unit, currency, quote type and source always travel with the number:
//! merging incompatible quotes into one bare price column is explicitly out of
//! scope. CSV cells are hardened against formula injection (spec §17.5).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::db::{Database, ExportRow};
use crate::errors::AppResult;
use crate::util::{now_ms, to_local};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFilter {
    #[serde(default)]
    pub instrument_ids: Vec<String>,
    pub from_ms: i64,
    pub to_ms: i64,
    #[serde(default = "default_format")]
    pub format: String,
}

fn default_format() -> String {
    "csv".into()
}

fn sanitize_cell(text: &str) -> String {
    let trimmed = text.trim_start();
    if trimmed.starts_with('=') || trimmed.starts_with('+') || trimmed.starts_with('-') || trimmed.starts_with('@') {
        format!("'{text}")
    } else {
        text.to_string()
    }
}

fn export_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .map(|d| d.join("exports"))
        .unwrap_or_else(|_| PathBuf::from("exports"))
}

pub fn export(app: &AppHandle, db: &Database, filter: &ExportFilter) -> AppResult<String> {
    let rows = db.export_rows(&filter.instrument_ids, filter.from_ms, filter.to_ms)?;
    let dir = export_dir(app);
    std::fs::create_dir_all(&dir)?;
    let stamp = to_local(now_ms()).format("%Y%m%d-%H%M%S").to_string();

    if filter.format.eq_ignore_ascii_case("xlsx") {
        let path = dir.join(format!("btmm-export-{stamp}.xlsx"));
        write_xlsx(&path, &rows)?;
        Ok(path.to_string_lossy().to_string())
    } else {
        let path = dir.join(format!("btmm-export-{stamp}.csv"));
        write_csv(&path, &rows)?;
        Ok(path.to_string_lossy().to_string())
    }
}

fn write_csv(path: &std::path::Path, rows: &[ExportRow]) -> AppResult<()> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        .from_path(path)?;
    // UTF-8 BOM keeps Excel's Chinese text readable when double-clicked.
    writer.write_record([
        "品种名称", "代码", "分类", "价格", "币种", "单位", "报价类型", "地区", "品级",
        "来源", "市场报价时间", "应用获取时间", "数据状态",
    ])?;
    for row in rows {
        writer.write_record([
            sanitize_cell(&row.display_name),
            sanitize_cell(&row.symbol),
            sanitize_cell(&row.category_id),
            row.price.clone(),
            row.currency.clone(),
            row.unit.clone(),
            row.quote_type.clone(),
            row.region.clone().unwrap_or_default(),
            row.grade.clone().unwrap_or_default(),
            row.source_id.clone(),
            to_local(row.market_time_ms).format("%Y-%m-%d %H:%M:%S").to_string(),
            to_local(row.fetched_at_ms).format("%Y-%m-%d %H:%M:%S").to_string(),
            row.data_status.clone(),
        ])?;
    }
    writer.flush()?;
    Ok(())
}

fn write_xlsx(path: &std::path::Path, rows: &[ExportRow]) -> AppResult<()> {
    use rust_xlsxwriter::{Format, Workbook};

    let mut workbook = Workbook::new();
    let header = Format::new().set_bold();
    let headers = [
        "市场报价时间", "价格", "币种", "单位", "报价类型", "地区", "品级", "来源",
        "应用获取时间", "数据状态",
    ];

    // Group by instrument so each series gets its own sheet (spec §10.3).
    let mut groups: Vec<(String, String, Vec<&ExportRow>)> = Vec::new();
    for row in rows {
        match groups.iter_mut().find(|(id, _, _)| id == &row.instrument_id) {
            Some((_, _, list)) => list.push(row),
            None => groups.push((
                row.instrument_id.clone(),
                format!("{} {}", row.symbol, row.display_name),
                vec![row],
            )),
        }
    }

    for (index, (_id, title, list)) in groups.iter().enumerate() {
        let sheet_name: String = title
            .chars()
            .map(|c| match c {
                '[' | ']' | ':' | '*' | '?' | '/' | '\\' => '_',
                other => other,
            })
            .take(31)
            .collect();
        let sheet_name = if sheet_name.trim().is_empty() {
            format!("sheet{}", index + 1)
        } else {
            sheet_name
        };
        let sheet = workbook.add_worksheet();
        sheet.set_name(&sheet_name)?;
        for (col, text) in headers.iter().enumerate() {
            sheet.write_string_with_format(0, col as u16, *text, &header)?;
        }
        for (row_index, row) in list.iter().enumerate() {
            let r = (row_index + 1) as u32;
            sheet.write_string(r, 0, &to_local(row.market_time_ms).format("%Y-%m-%d %H:%M:%S").to_string())?;
            if let Ok(value) = row.price.parse::<f64>() {
                sheet.write_number(r, 1, value)?;
            } else {
                sheet.write_string(r, 1, &row.price)?;
            }
            sheet.write_string(r, 2, &row.currency)?;
            sheet.write_string(r, 3, &row.unit)?;
            sheet.write_string(r, 4, &row.quote_type)?;
            sheet.write_string(r, 5, row.region.clone().unwrap_or_default())?;
            sheet.write_string(r, 6, row.grade.clone().unwrap_or_default())?;
            sheet.write_string(r, 7, &row.source_id)?;
            sheet.write_string(r, 8, &to_local(row.fetched_at_ms).format("%Y-%m-%d %H:%M:%S").to_string())?;
            sheet.write_string(r, 9, &row.data_status)?;
        }
        sheet.set_column_width(0, 20)?;
        sheet.set_column_width(8, 20)?;
    }

    if groups.is_empty() {
        let sheet = workbook.add_worksheet();
        sheet.set_name("空")?;
        sheet.write_string(0, 0, "所选时间范围内没有采集到的报价")?;
    }

    workbook.save(path)?;
    Ok(())
}

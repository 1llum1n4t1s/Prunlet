//! 末尾名・深いツリーの単体テスト。

use super::*;

/// `\\?\`形にして、Win32の名前変換（末尾のピリオド・空白の除去）を通さずに作る。
pub(super) fn verbatim(path: &Path) -> PathBuf {
    PathBuf::from(format!(r"\\?\{}", path.display()))
}
/// 外部入力用の規則では拒否される名前（末尾のピリオド・空白）の子を持つ`root`を作る。
pub(super) fn trailing_name_tree(label: &str) -> Result<(PathBuf, PathBuf)> {
    let base = fixture(label)?;
    let root = base.join("root");
    std::fs::create_dir(&root)?;
    let dot = root.join("dot.");
    std::fs::create_dir(verbatim(&dot))?;
    std::fs::write(verbatim(&dot.join("inner .txt")), b"inner")?;
    std::fs::write(verbatim(&root.join("space ")), b"space")?;
    std::fs::write(root.join("plain.txt"), b"plain")?;
    Ok((base, root))
}
#[test]
fn trailing_name_children_pass_capture() -> Result<()> {
    let (base, root) = trailing_name_tree("trailing-capture")?;
    let _cleanup = Cleanup(base);
    let tree = capture(&root)?;
    assert_eq!(tree.len(), 5);
    assert_eq!(tree[0].children, ["dot.", "plain.txt", "space "]);
    for name in [r"dot.", r"dot.\inner .txt", "space "] {
        assert!(
            tree.iter().any(|entry| entry.path == root.join(name)),
            "{name}"
        );
    }
    // 外部入力（利用者の指定）としては従来どおり拒否する。
    assert!(path::file_delete_absolute(&root.join("dot.")).is_err());
    assert!(path::absolute(&root.join("space ")).is_err());
    Ok(())
}
#[test]
fn trailing_name_children_match_across_sync_and_permanent_paths() -> Result<()> {
    let (base, root) = trailing_name_tree("trailing-paths")?;
    let _cleanup = Cleanup(base.clone());
    let config = case_sensitive_config(&base)?;
    // 同期削除のdry-runはゴミ箱移動として受理する。
    let dry = delete(&config, std::slice::from_ref(&root), true, true, None)?;
    assert_eq!(dry.items[0].status, "would_recycle", "{:?}", dry.items[0]);
    // 永久削除（サイズ超過・即時削除ボリュームの経路）も同じツリーを捕捉して削除できる。
    let mut prepared = prepare(&config, &root, true)?
        .ok_or_else(|| anyhow::anyhow!("Missing trailing-name fixture root"))?;
    prepared.root.take();
    let mut started = false;
    permanent_delete_probed(&config, &mut prepared, true, &mut started, &NoProbe)?;
    assert!(started);
    assert!(!root.exists());
    // 同期削除の実行結果は、ボリュームの設定で決まる。
    // - 即時削除設定のボリューム（手元のTEMPなど）: 固定削除へ進み`permanently_deleted`になる。
    // - ゴミ箱が有効なボリューム（GitHubランナーのD:など）: Shellは末尾が`.`・空白の名前を
    //   Win32の名前変換で開けず、HRESULT 0x80070002（ファイルなし）を返す。ゴミ箱へ移せたと
    //   確認できないため`ambiguous`で再送せず、元のrootを残す。安全側の判定であり、緩めない。
    // どれになったかを出力し、上記以外（別のHRESULT・rootの消失を伴う`ambiguous`など）は失敗にする。
    let (recycle_base, recycled) = trailing_name_tree("trailing-recycle")?;
    let _recycle_cleanup = Cleanup(recycle_base);
    let result = delete(&config, std::slice::from_ref(&recycled), false, true, None)?;
    eprintln!(
        "trailing-name sync delete status: {}",
        result.items[0].status
    );
    let item = &result.items[0];
    match item.status.as_str() {
        "recycled" | "permanently_deleted" => assert!(!recycled.exists(), "{item:?}"),
        "ambiguous" => {
            let error = item.error.as_deref().unwrap_or_default();
            assert!(
                error.contains("0x80070002") && error.contains("was not retried"),
                "{item:?}"
            );
            assert!(recycled.exists(), "{item:?}");
        }
        _ => panic!("{item:?}"),
    }
    Ok(())
}

# K-05 真实接口探测：候选明细缺失，not_verified

> 判据 DOC-43 v1.0（sha `25630fb3…df50`）。只记录观测，不合成有效率，不判 pass。

- 新建量具 `tests/e2e/kpi/k05_search_effectiveness.py`：只接受由真实搜索量具产出的候选
  JSONL，自己重算每个候选对应文件的 sha256，按前 20 条去重候选计算「校验通过/有效候选」；
  超时查询计失败；3 轮 ×100 查询。**没有真实候选来源时拒绝生成有效率**。
- 在 221 上对真实守护进程（K-03 的 `127.0.0.1:18000`）执行 `--probe-port 18000`：
  两次查询均返回 `ok=true`，`result` 字段只有 `count` 与 `hit_node`，
  `has_candidate_list=false`，`count=0`。详见 `k05-probe.json`。
- 因此无法按已签分母取得「前 20 条去重候选」与内容 hash；公共 eD2K 搜索量具
  （`coldrevive-ed2k search --public`）不能受控注入 50% 污染，且会触碰公网，
  未经授权不做。K-05 记 **not_verified**，不写任何有效率数字。
- 后续关闭条件：提供可在受控环境返回候选明细与内容 hash 的真实搜索接口，
  并用真实污染候选（占候选池 50%）跑满 3×100 查询；不得调 served count 冒充候选。
- 六个门禁机器字段零改动；不写「搜索达标」。

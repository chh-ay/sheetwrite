# Auditable render benchmark

Protocol version: **1**  
Run ID: `fcae5383-89f3-4a10-b082-efc21939eaf2`  
Matrix: **complete and successful**

## Environment

| Field | Value |
|:--|:--|
| Commit | `69359099e40313bd9aadcfd2d03229b802138c21` (clean) |
| Timestamp | 2026-11-28T13:14:22.565Z |
| Runtime | Bun 1.4.4; Node 26.3.0 |
| Browser | 153.0.8010.12 |
| OS / arch | linux 7.3.0-4-cachyos / x64 |
| CPU | 12th Gen Intel(R) Core(TM) i9-12900H |
| Engines | Sheetwrite 0.7.0; Handsontable 18.1.2 |
| Dataset | seed 1592639710; 100,000 rows = `fnv1a32:178eac66` |
| Viewport | 640 × 480 |
| Sampling | 5 excluded warmup aggregate(s), 3 measured aggregate(s), minimum 100 ms each |
| Counterbalance | seed 1371602926; round 1: handsontable → sheetwrite; round 2: sheetwrite → handsontable; round 3: handsontable → sheetwrite; round 4: sheetwrite → handsontable; round 5: handsontable → sheetwrite; round 6: sheetwrite → handsontable; round 7: handsontable → sheetwrite; round 8: sheetwrite → handsontable; round 9: handsontable → sheetwrite; round 10: sheetwrite → handsontable |
| Browser launches | 20 attempt(s); 0 failed attempt(s), all recorded in raw JSON |

Every cell below is linked to the raw JSON. Timings are per logical operation and use every measured sample; p95 is linearly interpolated and MAD is the median absolute deviation. Setup, cleanup, and declared warmups are excluded.

## Results

| round | rows | scenario / raw identity | Sheetwrite | Handsontable |
|---:|---:|:--|:--|:--|
| 1 | 100,000 | [`r1-100000-scroll-down.top-left`](./render-results.json) | median 0.21074 ms; p95 0.22398; MAD 0.01193; 3 samples / 1422 ops | median 39.567 ms; p95 39.597; MAD 0.03333; 3 samples / 9 ops |
| 1 | 100,000 | [`r1-100000-scroll-down.middle`](./render-results.json) | median 0.29941 ms; p95 0.30855; MAD 0.01016; 3 samples / 1011 ops | median 12.963 ms; p95 16.619; MAD 0.23750; 3 samples / 24 ops |
| 1 | 100,000 | [`r1-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05669 ms; p95 0.06515; MAD 0.00381; 3 samples / 5170 ops | median 19.933 ms; p95 21.847; MAD 0.03333; 3 samples / 17 ops |
| 1 | 100,000 | [`r1-100000-scroll-right.top-left`](./render-results.json) | median 0.11640 ms; p95 0.12286; MAD 0.00718; 3 samples / 2598 ops | median 34.733 ms; p95 38.603; MAD 3.658; 3 samples / 10 ops |
| 1 | 100,000 | [`r1-100000-edit-open.top-left`](./render-results.json) | median 0.32745 ms; p95 0.34371; MAD 0.01807; 3 samples / 941 ops | median 2.134 ms; p95 2.221; MAD 0.09707; 3 samples / 142 ops |
| 1 | 100,000 | [`r1-100000-edit-open.middle`](./render-results.json) | median 0.28686 ms; p95 0.30086; MAD 0.00381; 3 samples / 1035 ops | median 2.110 ms; p95 2.132; MAD 0.02363; 3 samples / 144 ops |
| 1 | 100,000 | [`r1-100000-edit-open.bottom-right`](./render-results.json) | median 0.29586 ms; p95 0.55336; MAD 0.00115; 3 samples / 850 ops | median 2.850 ms; p95 2.859; MAD 0.01000; 3 samples / 107 ops |
| 1 | 100,000 | [`r1-100000-edit-commit.middle`](./render-results.json) | median 0.74444 ms; p95 0.82594; MAD 0.00222; 3 samples / 390 ops | median 14.671 ms; p95 17.142; MAD 0.14286; 3 samples / 20 ops |
| 1 | 100,000 | [`r1-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.911 ms; p95 3.143; MAD 0.25732; 3 samples / 119 ops | median 31.775 ms; p95 34.048; MAD 1.100; 3 samples / 11 ops |
| 1 | 100,000 | [`r1-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.463 ms; p95 2.629; MAD 0.01951; 3 samples / 120 ops | median 28.300 ms; p95 39.580; MAD 1.000; 3 samples / 11 ops |
| 1 | 100,000 | [`r1-100000-arrow-down.top-left`](./render-results.json) | median 0.10694 ms; p95 0.12873; MAD 0.00068; 3 samples / 2642 ops | median 2.770 ms; p95 2.770; MAD 0.00000; 3 samples / 112 ops |
| 1 | 100,000 | [`r1-100000-arrow-right.middle`](./render-results.json) | median 0.10593 ms; p95 0.10746; MAD 0.00170; 3 samples / 2869 ops | median 2.776 ms; p95 3.162; MAD 0.06778; 3 samples / 113 ops |
| 1 | 100,000 | [`r1-100000-formatted-paint.top-left`](./render-results.json) | median 0.66250 ms; p95 0.76062; MAD 0.01370; 3 samples / 469 ops | median 11.578 ms; p95 11.598; MAD 0.02222; 3 samples / 27 ops |
| 1 | 100,000 | [`r1-100000-merge-heavy.paint`](./render-results.json) | median 0.56699 ms; p95 0.81163; MAD 0.15882; 3 samples / 606 ops | median 11.900 ms; p95 12.030; MAD 0.03333; 3 samples / 27 ops |
| 2 | 100,000 | [`r2-100000-scroll-down.top-left`](./render-results.json) | median 0.21761 ms; p95 0.23155; MAD 0.01291; 3 samples / 1379 ops | median 39.533 ms; p95 39.563; MAD 0.03333; 3 samples / 9 ops |
| 2 | 100,000 | [`r2-100000-scroll-down.middle`](./render-results.json) | median 0.33430 ms; p95 0.34516; MAD 0.01206; 3 samples / 950 ops | median 12.812 ms; p95 12.891; MAD 0.08750; 3 samples / 25 ops |
| 2 | 100,000 | [`r2-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05214 ms; p95 0.05368; MAD 0.00056; 3 samples / 5716 ops | median 20.440 ms; p95 20.962; MAD 0.57333; 3 samples / 16 ops |
| 2 | 100,000 | [`r2-100000-scroll-right.top-left`](./render-results.json) | median 0.12165 ms; p95 0.12708; MAD 0.00602; 3 samples / 2508 ops | median 30.975 ms; p95 32.842; MAD 0.05000; 3 samples / 12 ops |
| 2 | 100,000 | [`r2-100000-edit-open.top-left`](./render-results.json) | median 0.30960 ms; p95 0.32086; MAD 0.00688; 3 samples / 966 ops | median 2.191 ms; p95 2.197; MAD 0.00652; 3 samples / 143 ops |
| 2 | 100,000 | [`r2-100000-edit-open.middle`](./render-results.json) | median 0.29851 ms; p95 0.30452; MAD 0.00523; 3 samples / 1005 ops | median 2.055 ms; p95 2.120; MAD 0.07256; 3 samples / 147 ops |
| 2 | 100,000 | [`r2-100000-edit-open.bottom-right`](./render-results.json) | median 0.29240 ms; p95 0.47218; MAD 0.00389; 3 samples / 894 ops | median 2.831 ms; p95 2.867; MAD 0.02500; 3 samples / 107 ops |
| 2 | 100,000 | [`r2-100000-edit-commit.middle`](./render-results.json) | median 0.89732 ms; p95 1.077; MAD 0.18526; 3 samples / 345 ops | median 14.829 ms; p95 21.049; MAD 0.05714; 3 samples / 19 ops |
| 2 | 100,000 | [`r2-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.445 ms; p95 3.891; MAD 0.65182; 3 samples / 128 ops | median 32.025 ms; p95 32.070; MAD 0.05000; 3 samples / 12 ops |
| 2 | 100,000 | [`r2-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.527 ms; p95 2.758; MAD 0.23659; 3 samples / 120 ops | median 29.850 ms; p95 38.955; MAD 0.77500; 3 samples / 11 ops |
| 2 | 100,000 | [`r2-100000-arrow-down.top-left`](./render-results.json) | median 0.11062 ms; p95 0.11408; MAD 0.00385; 3 samples / 2748 ops | median 2.687 ms; p95 2.755; MAD 0.01579; 3 samples / 113 ops |
| 2 | 100,000 | [`r2-100000-arrow-right.middle`](./render-results.json) | median 0.10373 ms; p95 0.10481; MAD 0.00021; 3 samples / 2884 ops | median 2.692 ms; p95 2.809; MAD 0.10749; 3 samples / 113 ops |
| 2 | 100,000 | [`r2-100000-formatted-paint.top-left`](./render-results.json) | median 0.70702 ms; p95 0.73445; MAD 0.03048; 3 samples / 531 ops | median 11.711 ms; p95 11.811; MAD 0.10000; 3 samples / 27 ops |
| 2 | 100,000 | [`r2-100000-merge-heavy.paint`](./render-results.json) | median 0.41883 ms; p95 0.53291; MAD 0.00561; 3 samples / 696 ops | median 11.889 ms; p95 12.039; MAD 0.01111; 3 samples / 27 ops |
| 3 | 100,000 | [`r3-100000-scroll-down.top-left`](./render-results.json) | median 0.22097 ms; p95 0.26082; MAD 0.02236; 3 samples / 1335 ops | median 39.467 ms; p95 39.977; MAD 0.20000; 3 samples / 9 ops |
| 3 | 100,000 | [`r3-100000-scroll-down.middle`](./render-results.json) | median 0.32551 ms; p95 0.33185; MAD 0.00704; 3 samples / 999 ops | median 12.850 ms; p95 12.929; MAD 0.08750; 3 samples / 25 ops |
| 3 | 100,000 | [`r3-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05271 ms; p95 0.05575; MAD 0.00337; 3 samples / 5717 ops | median 20.180 ms; p95 20.630; MAD 0.06000; 3 samples / 15 ops |
| 3 | 100,000 | [`r3-100000-scroll-right.top-left`](./render-results.json) | median 0.11848 ms; p95 0.11976; MAD 0.00142; 3 samples / 2591 ops | median 30.950 ms; p95 32.232; MAD 0.15000; 3 samples / 12 ops |
| 3 | 100,000 | [`r3-100000-edit-open.top-left`](./render-results.json) | median 0.30831 ms; p95 0.31803; MAD 0.00497; 3 samples / 969 ops | median 2.090 ms; p95 2.090; MAD 0.00000; 3 samples / 145 ops |
| 3 | 100,000 | [`r3-100000-edit-open.middle`](./render-results.json) | median 0.29970 ms; p95 0.49435; MAD 0.00786; 3 samples / 871 ops | median 2.063 ms; p95 2.065; MAD 0.00204; 3 samples / 147 ops |
| 3 | 100,000 | [`r3-100000-edit-open.bottom-right`](./render-results.json) | median 0.34309 ms; p95 0.42772; MAD 0.05627; 3 samples / 882 ops | median 3.423 ms; p95 3.611; MAD 0.20881; 3 samples / 93 ops |
| 3 | 100,000 | [`r3-100000-edit-commit.middle`](./render-results.json) | median 0.75338 ms; p95 0.84186; MAD 0.02730; 3 samples / 389 ops | median 14.686 ms; p95 14.776; MAD 0.10000; 3 samples / 21 ops |
| 3 | 100,000 | [`r3-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.471 ms; p95 2.915; MAD 0.49359; 3 samples / 137 ops | median 31.975 ms; p95 33.678; MAD 0.62500; 3 samples / 11 ops |
| 3 | 100,000 | [`r3-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.468 ms; p95 3.093; MAD 0.02683; 3 samples / 114 ops | median 28.850 ms; p95 40.595; MAD 0.02500; 3 samples / 11 ops |
| 3 | 100,000 | [`r3-100000-arrow-down.top-left`](./render-results.json) | median 0.10277 ms; p95 0.10393; MAD 0.00129; 3 samples / 2944 ops | median 2.762 ms; p95 2.884; MAD 0.06743; 3 samples / 110 ops |
| 3 | 100,000 | [`r3-100000-arrow-right.middle`](./render-results.json) | median 0.10616 ms; p95 0.10706; MAD 0.00001; 3 samples / 2821 ops | median 2.743 ms; p95 2.765; MAD 0.02432; 3 samples / 112 ops |
| 3 | 100,000 | [`r3-100000-formatted-paint.top-left`](./render-results.json) | median 0.56932 ms; p95 1.300; MAD 0.17406; 3 samples / 505 ops | median 11.567 ms; p95 11.617; MAD 0.02222; 3 samples / 27 ops |
| 3 | 100,000 | [`r3-100000-merge-heavy.paint`](./render-results.json) | median 0.62414 ms; p95 0.97222; MAD 0.21928; 3 samples / 551 ops | median 11.878 ms; p95 12.018; MAD 0.02222; 3 samples / 27 ops |
| 4 | 100,000 | [`r4-100000-scroll-down.top-left`](./render-results.json) | median 0.21505 ms; p95 0.21628; MAD 0.00136; 3 samples / 1412 ops | median 39.367 ms; p95 40.597; MAD 0.06667; 3 samples / 9 ops |
| 4 | 100,000 | [`r4-100000-scroll-down.middle`](./render-results.json) | median 0.30769 ms; p95 0.31202; MAD 0.00481; 3 samples / 990 ops | median 12.850 ms; p95 12.850; MAD 0.00000; 3 samples / 25 ops |
| 4 | 100,000 | [`r4-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05291 ms; p95 0.05466; MAD 0.00170; 3 samples / 5670 ops | median 21.720 ms; p95 22.890; MAD 1.060; 3 samples / 15 ops |
| 4 | 100,000 | [`r4-100000-scroll-right.top-left`](./render-results.json) | median 0.10988 ms; p95 0.13559; MAD 0.00095; 3 samples / 2552 ops | median 31.225 ms; p95 32.957; MAD 0.40000; 3 samples / 12 ops |
| 4 | 100,000 | [`r4-100000-edit-open.top-left`](./render-results.json) | median 0.32395 ms; p95 0.53619; MAD 0.03264; 3 samples / 833 ops | median 2.503 ms; p95 3.010; MAD 0.48250; 3 samples / 123 ops |
| 4 | 100,000 | [`r4-100000-edit-open.middle`](./render-results.json) | median 0.29940 ms; p95 0.30184; MAD 0.00271; 3 samples / 1006 ops | median 2.138 ms; p95 3.370; MAD 0.10030; 3 samples / 126 ops |
| 4 | 100,000 | [`r4-100000-edit-open.bottom-right`](./render-results.json) | median 0.30734 ms; p95 0.35480; MAD 0.01293; 3 samples / 955 ops | median 2.776 ms; p95 2.818; MAD 0.04655; 3 samples / 110 ops |
| 4 | 100,000 | [`r4-100000-edit-commit.middle`](./render-results.json) | median 0.80560 ms; p95 1.471; MAD 0.10560; 3 samples / 333 ops | median 14.586 ms; p95 15.023; MAD 0.10000; 3 samples / 21 ops |
| 4 | 100,000 | [`r4-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.679 ms; p95 3.358; MAD 0.32778; 3 samples / 111 ops | median 32.300 ms; p95 32.435; MAD 0.15000; 3 samples / 12 ops |
| 4 | 100,000 | [`r4-100000-altering.remove-5-rows-top`](./render-results.json) | median 1.911 ms; p95 3.197; MAD 0.00377; 3 samples / 136 ops | median 28.175 ms; p95 34.978; MAD 0.40000; 3 samples / 11 ops |
| 4 | 100,000 | [`r4-100000-arrow-down.top-left`](./render-results.json) | median 0.10593 ms; p95 0.17364; MAD 0.00722; 3 samples / 2509 ops | median 2.909 ms; p95 3.073; MAD 0.18234; 3 samples / 106 ops |
| 4 | 100,000 | [`r4-100000-arrow-right.middle`](./render-results.json) | median 0.10373 ms; p95 0.13485; MAD 0.00262; 3 samples / 2677 ops | median 2.724 ms; p95 2.867; MAD 0.01892; 3 samples / 109 ops |
| 4 | 100,000 | [`r4-100000-formatted-paint.top-left`](./render-results.json) | median 0.51122 ms; p95 0.58679; MAD 0.06032; 3 samples / 605 ops | median 11.544 ms; p95 11.644; MAD 0.01111; 3 samples / 27 ops |
| 4 | 100,000 | [`r4-100000-merge-heavy.paint`](./render-results.json) | median 0.45090 ms; p95 0.64584; MAD 0.00993; 3 samples / 609 ops | median 11.878 ms; p95 11.988; MAD 0.04444; 3 samples / 27 ops |
| 5 | 100,000 | [`r5-100000-scroll-down.top-left`](./render-results.json) | median 0.21548 ms; p95 0.22150; MAD 0.00669; 3 samples / 1413 ops | median 39.233 ms; p95 39.953; MAD 0.23333; 3 samples / 9 ops |
| 5 | 100,000 | [`r5-100000-scroll-down.middle`](./render-results.json) | median 0.27741 ms; p95 0.31374; MAD 0.00061; 3 samples / 1040 ops | median 12.775 ms; p95 12.899; MAD 0.13750; 3 samples / 24 ops |
| 5 | 100,000 | [`r5-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05634 ms; p95 0.05866; MAD 0.00258; 3 samples / 5381 ops | median 20.560 ms; p95 20.650; MAD 0.10000; 3 samples / 15 ops |
| 5 | 100,000 | [`r5-100000-scroll-right.top-left`](./render-results.json) | median 0.13210 ms; p95 0.13652; MAD 0.00491; 3 samples / 2448 ops | median 30.900 ms; p95 31.417; MAD 0.07500; 3 samples / 12 ops |
| 5 | 100,000 | [`r5-100000-edit-open.top-left`](./render-results.json) | median 0.29851 ms; p95 0.31768; MAD 0.00265; 3 samples / 986 ops | median 2.515 ms; p95 2.789; MAD 0.30444; 3 samples / 124 ops |
| 5 | 100,000 | [`r5-100000-edit-open.middle`](./render-results.json) | median 0.31053 ms; p95 0.33883; MAD 0.01349; 3 samples / 953 ops | median 2.112 ms; p95 3.352; MAD 0.04107; 3 samples / 126 ops |
| 5 | 100,000 | [`r5-100000-edit-open.bottom-right`](./render-results.json) | median 0.30090 ms; p95 0.43408; MAD 0.00474; 3 samples / 895 ops | median 2.819 ms; p95 2.948; MAD 0.00833; 3 samples / 106 ops |
| 5 | 100,000 | [`r5-100000-edit-commit.middle`](./render-results.json) | median 0.80400 ms; p95 0.85631; MAD 0.00160; 3 samples / 382 ops | median 14.586 ms; p95 14.869; MAD 0.02857; 3 samples / 21 ops |
| 5 | 100,000 | [`r5-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.377 ms; p95 3.474; MAD 0.42860; 3 samples / 125 ops | median 30.525 ms; p95 31.380; MAD 0.60000; 3 samples / 12 ops |
| 5 | 100,000 | [`r5-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.036 ms; p95 3.136; MAD 0.08985; 3 samples / 133 ops | median 29.175 ms; p95 39.997; MAD 1.675; 3 samples / 11 ops |
| 5 | 100,000 | [`r5-100000-arrow-down.top-left`](./render-results.json) | median 0.10799 ms; p95 0.12243; MAD 0.00759; 3 samples / 2729 ops | median 2.811 ms; p95 3.044; MAD 0.13216; 3 samples / 107 ops |
| 5 | 100,000 | [`r5-100000-arrow-right.middle`](./render-results.json) | median 0.10298 ms; p95 0.18887; MAD 0.00248; 3 samples / 2472 ops | median 2.730 ms; p95 2.780; MAD 0.05638; 3 samples / 111 ops |
| 5 | 100,000 | [`r5-100000-formatted-paint.top-left`](./render-results.json) | median 0.51546 ms; p95 0.57056; MAD 0.05583; 3 samples / 605 ops | median 11.622 ms; p95 11.942; MAD 0.06667; 3 samples / 27 ops |
| 5 | 100,000 | [`r5-100000-merge-heavy.paint`](./render-results.json) | median 0.44141 ms; p95 0.61940; MAD 0.00808; 3 samples / 629 ops | median 11.933 ms; p95 12.023; MAD 0.06667; 3 samples / 27 ops |
| 6 | 100,000 | [`r6-100000-scroll-down.top-left`](./render-results.json) | median 0.24963 ms; p95 0.26821; MAD 0.02064; 3 samples / 1255 ops | median 39.400 ms; p95 39.400; MAD 0.00000; 3 samples / 9 ops |
| 6 | 100,000 | [`r6-100000-scroll-down.middle`](./render-results.json) | median 0.28225 ms; p95 0.30123; MAD 0.00107; 3 samples / 1041 ops | median 12.912 ms; p95 12.913; MAD 0.00000; 3 samples / 25 ops |
| 6 | 100,000 | [`r6-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05192 ms; p95 0.05478; MAD 0.00011; 3 samples / 5698 ops | median 21.700 ms; p95 22.870; MAD 1.300; 3 samples / 16 ops |
| 6 | 100,000 | [`r6-100000-scroll-right.top-left`](./render-results.json) | median 0.11442 ms; p95 0.13869; MAD 0.00381; 3 samples / 2487 ops | median 31.000 ms; p95 31.855; MAD 0.12500; 3 samples / 12 ops |
| 6 | 100,000 | [`r6-100000-edit-open.top-left`](./render-results.json) | median 0.32532 ms; p95 0.39150; MAD 0.01054; 3 samples / 888 ops | median 2.256 ms; p95 2.373; MAD 0.13016; 3 samples / 136 ops |
| 6 | 100,000 | [`r6-100000-edit-open.middle`](./render-results.json) | median 0.32462 ms; p95 0.49492; MAD 0.02491; 3 samples / 854 ops | median 2.121 ms; p95 2.875; MAD 0.08883; 3 samples / 132 ops |
| 6 | 100,000 | [`r6-100000-edit-open.bottom-right`](./render-results.json) | median 0.29384 ms; p95 0.31538; MAD 0.00702; 3 samples / 1005 ops | median 2.857 ms; p95 3.433; MAD 0.08378; 3 samples / 103 ops |
| 6 | 100,000 | [`r6-100000-edit-commit.middle`](./render-results.json) | median 0.72971 ms; p95 0.82272; MAD 0.03110; 3 samples / 403 ops | median 14.914 ms; p95 15.146; MAD 0.25714; 3 samples / 21 ops |
| 6 | 100,000 | [`r6-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.880 ms; p95 3.226; MAD 0.38452; 3 samples / 111 ops | median 30.575 ms; p95 33.208; MAD 0.07500; 3 samples / 11 ops |
| 6 | 100,000 | [`r6-100000-altering.remove-5-rows-top`](./render-results.json) | median 1.869 ms; p95 3.944; MAD 0.06138; 3 samples / 134 ops | median 30.500 ms; p95 99.710; MAD 1.575; 3 samples / 9 ops |
| 6 | 100,000 | [`r6-100000-arrow-down.top-left`](./render-results.json) | median 0.10423 ms; p95 0.10803; MAD 0.00188; 3 samples / 2870 ops | median 2.786 ms; p95 3.006; MAD 0.10190; 3 samples / 107 ops |
| 6 | 100,000 | [`r6-100000-arrow-right.middle`](./render-results.json) | median 0.10449 ms; p95 0.13811; MAD 0.00151; 3 samples / 2633 ops | median 2.727 ms; p95 2.742; MAD 0.01622; 3 samples / 112 ops |
| 6 | 100,000 | [`r6-100000-formatted-paint.top-left`](./render-results.json) | median 0.64277 ms; p95 0.96428; MAD 0.09932; 3 samples / 469 ops | median 11.611 ms; p95 11.701; MAD 0.03333; 3 samples / 27 ops |
| 6 | 100,000 | [`r6-100000-merge-heavy.paint`](./render-results.json) | median 0.58198 ms; p95 0.65422; MAD 0.08027; 3 samples / 571 ops | median 11.911 ms; p95 12.001; MAD 0.05556; 3 samples / 27 ops |
| 7 | 100,000 | [`r7-100000-scroll-down.top-left`](./render-results.json) | median 0.21118 ms; p95 0.21321; MAD 0.00225; 3 samples / 1436 ops | median 38.867 ms; p95 40.067; MAD 0.36667; 3 samples / 9 ops |
| 7 | 100,000 | [`r7-100000-scroll-down.middle`](./render-results.json) | median 0.28305 ms; p95 0.31677; MAD 0.00103; 3 samples / 1022 ops | median 12.888 ms; p95 12.910; MAD 0.02500; 3 samples / 25 ops |
| 7 | 100,000 | [`r7-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05684 ms; p95 0.05810; MAD 0.00140; 3 samples / 5319 ops | median 20.380 ms; p95 21.088; MAD 0.44667; 3 samples / 17 ops |
| 7 | 100,000 | [`r7-100000-scroll-right.top-left`](./render-results.json) | median 0.11312 ms; p95 0.13815; MAD 0.00432; 3 samples / 2515 ops | median 31.025 ms; p95 33.612; MAD 0.00000; 3 samples / 11 ops |
| 7 | 100,000 | [`r7-100000-edit-open.top-left`](./render-results.json) | median 0.31281 ms; p95 0.31848; MAD 0.00630; 3 samples / 967 ops | median 2.309 ms; p95 2.688; MAD 0.24583; 3 samples / 130 ops |
| 7 | 100,000 | [`r7-100000-edit-open.middle`](./render-results.json) | median 0.29499 ms; p95 0.29578; MAD 0.00088; 3 samples / 1023 ops | median 2.066 ms; p95 3.603; MAD 0.03400; 3 samples / 127 ops |
| 7 | 100,000 | [`r7-100000-edit-open.bottom-right`](./render-results.json) | median 0.28629 ms; p95 0.41113; MAD 0.00272; 3 samples / 939 ops | median 2.866 ms; p95 2.894; MAD 0.03143; 3 samples / 106 ops |
| 7 | 100,000 | [`r7-100000-edit-commit.middle`](./render-results.json) | median 0.76970 ms; p95 0.93926; MAD 0.03146; 3 samples / 373 ops | median 14.757 ms; p95 14.821; MAD 0.07143; 3 samples / 21 ops |
| 7 | 100,000 | [`r7-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.042 ms; p95 4.979; MAD 0.25124; 3 samples / 127 ops | median 31.150 ms; p95 33.505; MAD 0.52500; 3 samples / 11 ops |
| 7 | 100,000 | [`r7-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.311 ms; p95 2.611; MAD 0.26442; 3 samples / 131 ops | median 29.375 ms; p95 48.297; MAD 1.250; 3 samples / 11 ops |
| 7 | 100,000 | [`r7-100000-arrow-down.top-left`](./render-results.json) | median 0.10822 ms; p95 0.14120; MAD 0.00405; 3 samples / 2576 ops | median 2.792 ms; p95 2.982; MAD 0.12851; 3 samples / 108 ops |
| 7 | 100,000 | [`r7-100000-arrow-right.middle`](./render-results.json) | median 0.10482 ms; p95 0.17091; MAD 0.00184; 3 samples / 2487 ops | median 2.833 ms; p95 3.210; MAD 0.13063; 3 samples / 104 ops |
| 7 | 100,000 | [`r7-100000-formatted-paint.top-left`](./render-results.json) | median 0.58480 ms; p95 0.64884; MAD 0.07116; 3 samples / 576 ops | median 11.633 ms; p95 11.633; MAD 0.00000; 3 samples / 27 ops |
| 7 | 100,000 | [`r7-100000-merge-heavy.paint`](./render-results.json) | median 0.42194 ms; p95 0.57584; MAD 0.01042; 3 samples / 664 ops | median 11.889 ms; p95 11.989; MAD 0.04444; 3 samples / 27 ops |
| 8 | 100,000 | [`r8-100000-scroll-down.top-left`](./render-results.json) | median 0.21456 ms; p95 0.21879; MAD 0.00469; 3 samples / 1418 ops | median 39.400 ms; p95 40.000; MAD 0.16667; 3 samples / 9 ops |
| 8 | 100,000 | [`r8-100000-scroll-down.middle`](./render-results.json) | median 0.29355 ms; p95 0.30944; MAD 0.01766; 3 samples / 1062 ops | median 12.725 ms; p95 12.973; MAD 0.17500; 3 samples / 24 ops |
| 8 | 100,000 | [`r8-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05531 ms; p95 0.05749; MAD 0.00015; 3 samples / 5353 ops | median 20.550 ms; p95 20.721; MAD 0.19000; 3 samples / 16 ops |
| 8 | 100,000 | [`r8-100000-scroll-right.top-left`](./render-results.json) | median 0.10833 ms; p95 0.11953; MAD 0.00234; 3 samples / 2703 ops | median 31.200 ms; p95 31.538; MAD 0.37500; 3 samples / 12 ops |
| 8 | 100,000 | [`r8-100000-edit-open.top-left`](./render-results.json) | median 0.31447 ms; p95 0.31616; MAD 0.00189; 3 samples / 973 ops | median 2.170 ms; p95 4.130; MAD 0.11919; 3 samples / 119 ops |
| 8 | 100,000 | [`r8-100000-edit-open.middle`](./render-results.json) | median 0.29645 ms; p95 0.45260; MAD 0.00601; 3 samples / 896 ops | median 2.067 ms; p95 2.357; MAD 0.00408; 3 samples / 142 ops |
| 8 | 100,000 | [`r8-100000-edit-open.bottom-right`](./render-results.json) | median 0.34830 ms; p95 0.40030; MAD 0.05675; 3 samples / 913 ops | median 2.850 ms; p95 2.936; MAD 0.05811; 3 samples / 108 ops |
| 8 | 100,000 | [`r8-100000-edit-commit.middle`](./render-results.json) | median 0.75985 ms; p95 0.95767; MAD 0.05281; 3 samples / 387 ops | median 14.843 ms; p95 16.231; MAD 0.35714; 3 samples / 21 ops |
| 8 | 100,000 | [`r8-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.502 ms; p95 2.590; MAD 0.09804; 3 samples / 146 ops | median 31.300 ms; p95 33.310; MAD 0.12500; 3 samples / 11 ops |
| 8 | 100,000 | [`r8-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.520 ms; p95 2.578; MAD 0.06462; 3 samples / 128 ops | median 29.500 ms; p95 95.560; MAD 1.400; 3 samples / 9 ops |
| 8 | 100,000 | [`r8-100000-arrow-down.top-left`](./render-results.json) | median 0.10683 ms; p95 0.11078; MAD 0.00125; 3 samples / 2786 ops | median 2.858 ms; p95 2.954; MAD 0.10637; 3 samples / 108 ops |
| 8 | 100,000 | [`r8-100000-arrow-right.middle`](./render-results.json) | median 0.10428 ms; p95 0.15320; MAD 0.00203; 3 samples / 2568 ops | median 2.719 ms; p95 2.869; MAD 0.07418; 3 samples / 110 ops |
| 8 | 100,000 | [`r8-100000-formatted-paint.top-left`](./render-results.json) | median 0.63174 ms; p95 0.64817; MAD 0.01826; 3 samples / 553 ops | median 11.556 ms; p95 11.576; MAD 0.02222; 3 samples / 27 ops |
| 8 | 100,000 | [`r8-100000-merge-heavy.paint`](./render-results.json) | median 0.63179 ms; p95 0.76225; MAD 0.13179; 3 samples / 506 ops | median 11.878 ms; p95 12.028; MAD 0.02222; 3 samples / 27 ops |
| 9 | 100,000 | [`r9-100000-scroll-down.top-left`](./render-results.json) | median 0.21904 ms; p95 0.23317; MAD 0.01570; 3 samples / 1377 ops | median 39.200 ms; p95 39.320; MAD 0.10000; 3 samples / 9 ops |
| 9 | 100,000 | [`r9-100000-scroll-down.middle`](./render-results.json) | median 0.31709 ms; p95 0.34406; MAD 0.02997; 3 samples / 969 ops | median 12.875 ms; p95 12.920; MAD 0.05000; 3 samples / 25 ops |
| 9 | 100,000 | [`r9-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05219 ms; p95 0.05685; MAD 0.00093; 3 samples / 5616 ops | median 21.660 ms; p95 22.560; MAD 1.00000; 3 samples / 15 ops |
| 9 | 100,000 | [`r9-100000-scroll-right.top-left`](./render-results.json) | median 0.11223 ms; p95 0.11371; MAD 0.00165; 3 samples / 2687 ops | median 30.975 ms; p95 33.157; MAD 0.00000; 3 samples / 11 ops |
| 9 | 100,000 | [`r9-100000-edit-open.top-left`](./render-results.json) | median 0.33543 ms; p95 0.52052; MAD 0.04245; 3 samples / 829 ops | median 2.703 ms; p95 3.139; MAD 0.48448; 3 samples / 126 ops |
| 9 | 100,000 | [`r9-100000-edit-open.middle`](./render-results.json) | median 0.30120 ms; p95 0.32579; MAD 0.01048; 3 samples / 983 ops | median 2.121 ms; p95 3.443; MAD 0.05349; 3 samples / 126 ops |
| 9 | 100,000 | [`r9-100000-edit-open.bottom-right`](./render-results.json) | median 0.28362 ms; p95 0.30158; MAD 0.00216; 3 samples / 1046 ops | median 2.757 ms; p95 2.965; MAD 0.00541; 3 samples / 108 ops |
| 9 | 100,000 | [`r9-100000-edit-commit.middle`](./render-results.json) | median 0.74296 ms; p95 1.010; MAD 0.05392; 3 samples / 378 ops | median 14.657 ms; p95 14.837; MAD 0.08571; 3 samples / 21 ops |
| 9 | 100,000 | [`r9-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.854 ms; p95 2.862; MAD 0.00880; 3 samples / 112 ops | median 31.750 ms; p95 32.358; MAD 0.67500; 3 samples / 12 ops |
| 9 | 100,000 | [`r9-100000-altering.remove-5-rows-top`](./render-results.json) | median 1.863 ms; p95 4.334; MAD 0.13193; 3 samples / 134 ops | median 29.975 ms; p95 32.450; MAD 1.800; 3 samples / 12 ops |
| 9 | 100,000 | [`r9-100000-arrow-down.top-left`](./render-results.json) | median 0.11362 ms; p95 0.11397; MAD 0.00039; 3 samples / 2771 ops | median 2.762 ms; p95 2.861; MAD 0.00811; 3 samples / 109 ops |
| 9 | 100,000 | [`r9-100000-arrow-right.middle`](./render-results.json) | median 0.11222 ms; p95 0.14021; MAD 0.00838; 3 samples / 2566 ops | median 2.800 ms; p95 3.198; MAD 0.07297; 3 samples / 104 ops |
| 9 | 100,000 | [`r9-100000-formatted-paint.top-left`](./render-results.json) | median 0.51117 ms; p95 0.62866; MAD 0.05153; 3 samples / 578 ops | median 11.533 ms; p95 11.903; MAD 0.00000; 3 samples / 27 ops |
| 9 | 100,000 | [`r9-100000-merge-heavy.paint`](./render-results.json) | median 0.56190 ms; p95 0.57402; MAD 0.01346; 3 samples / 664 ops | median 11.900 ms; p95 11.990; MAD 0.05556; 3 samples / 27 ops |
| 10 | 100,000 | [`r10-100000-scroll-down.top-left`](./render-results.json) | median 0.20492 ms; p95 0.22524; MAD 0.00106; 3 samples / 1420 ops | median 39.200 ms; p95 39.620; MAD 0.36667; 3 samples / 9 ops |
| 10 | 100,000 | [`r10-100000-scroll-down.middle`](./render-results.json) | median 0.30057 ms; p95 0.32132; MAD 0.01832; 3 samples / 1013 ops | median 12.988 ms; p95 18.566; MAD 0.27500; 3 samples / 23 ops |
| 10 | 100,000 | [`r10-100000-scroll-smooth.same-window`](./render-results.json) | median 0.05274 ms; p95 0.05432; MAD 0.00063; 3 samples / 5652 ops | median 20.400 ms; p95 24.072; MAD 0.28000; 3 samples / 15 ops |
| 10 | 100,000 | [`r10-100000-scroll-right.top-left`](./render-results.json) | median 0.11111 ms; p95 0.12489; MAD 0.00038; 3 samples / 2595 ops | median 31.250 ms; p95 33.395; MAD 0.42500; 3 samples / 11 ops |
| 10 | 100,000 | [`r10-100000-edit-open.top-left`](./render-results.json) | median 0.31184 ms; p95 0.32086; MAD 0.01003; 3 samples / 979 ops | median 2.083 ms; p95 2.133; MAD 0.01190; 3 samples / 144 ops |
| 10 | 100,000 | [`r10-100000-edit-open.middle`](./render-results.json) | median 0.30926 ms; p95 0.34405; MAD 0.01075; 3 samples / 947 ops | median 1.986 ms; p95 2.039; MAD 0.02353; 3 samples / 151 ops |
| 10 | 100,000 | [`r10-100000-edit-open.bottom-right`](./render-results.json) | median 0.29851 ms; p95 0.29931; MAD 0.00029; 3 samples / 1005 ops | median 2.797 ms; p95 2.832; MAD 0.03889; 3 samples / 109 ops |
| 10 | 100,000 | [`r10-100000-edit-commit.middle`](./render-results.json) | median 0.74222 ms; p95 0.81635; MAD 0.03017; 3 samples / 398 ops | median 14.643 ms; p95 21.444; MAD 0.01429; 3 samples / 19 ops |
| 10 | 100,000 | [`r10-100000-altering.insert-5-rows-top`](./render-results.json) | median 2.090 ms; p95 3.888; MAD 0.21366; 3 samples / 127 ops | median 30.725 ms; p95 32.503; MAD 1.700; 3 samples / 12 ops |
| 10 | 100,000 | [`r10-100000-altering.remove-5-rows-top`](./render-results.json) | median 2.454 ms; p95 2.458; MAD 0.00488; 3 samples / 127 ops | median 28.525 ms; p95 39.333; MAD 1.300; 3 samples / 11 ops |
| 10 | 100,000 | [`r10-100000-arrow-down.top-left`](./render-results.json) | median 0.10695 ms; p95 0.11402; MAD 0.00695; 3 samples / 2806 ops | median 2.743 ms; p95 3.053; MAD 0.10640; 3 samples / 108 ops |
| 10 | 100,000 | [`r10-100000-arrow-right.middle`](./render-results.json) | median 0.10277 ms; p95 0.12933; MAD 0.00011; 3 samples / 2704 ops | median 2.642 ms; p95 2.663; MAD 0.02368; 3 samples / 116 ops |
| 10 | 100,000 | [`r10-100000-formatted-paint.top-left`](./render-results.json) | median 0.68506 ms; p95 0.72764; MAD 0.04731; 3 samples / 537 ops | median 11.900 ms; p95 12.676; MAD 0.37778; 3 samples / 26 ops |
| 10 | 100,000 | [`r10-100000-merge-heavy.paint`](./render-results.json) | median 0.40444 ms; p95 1.152; MAD 0.00364; 3 samples / 579 ops | median 11.811 ms; p95 11.941; MAD 0.03333; 3 samples / 27 ops |

## Reproduce

- `bun run --filter '@sheetwrite/bench' bench:render`
- `bun run --filter '@sheetwrite/bench' bench:render:smoke -- --engine sheetwrite`
- `bun run --filter '@sheetwrite/bench' bench:render:smoke -- --engine handsontable`

The JSON artifact is authoritative. This Markdown file is generated from it and must not be edited by hand.

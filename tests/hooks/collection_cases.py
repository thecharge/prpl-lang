"""Exercise updates through retained values and subsequent reads."""

from prpl_assets import asset_text

UPDATES = {
    "pushgrowth": (asset_text("hooks/collection_cases/pushgrowth.prpl"), "-1 33999\n2048 100 8192 4095 8192\n33550336\n"),
    "mapalias": (asset_text("hooks/collection_cases/mapalias.prpl"), "1 1 1 1\n65 64 false 88\ntrue false k2 added\n"),
    "mapself": (asset_text("hooks/collection_cases/mapself.prpl"), "2 1 1\n"),
    "mapnul": (asset_text("hooks/collection_cases/mapnul.prpl"), "5 1 2 3 4 5\n"),
    "mapmerge": (asset_text("hooks/collection_cases/mapmerge.prpl"), "81 2 88 k100\n80 79 true\n"),
    "mapwords": (asset_text("hooks/collection_cases/mapwords.prpl"), "31 719400 22971 22933\n"),
    "mapfail": (asset_text("hooks/collection_cases/mapfail.prpl"), "-1 6000\n"),
    "mapcap": (asset_text("hooks/collection_cases/mapcap.prpl"), "0 0 777\n"),
    "mapwrap": (asset_text("hooks/collection_cases/mapwrap.prpl"), "10577700 3800 false 3799\n"),
    "pushalias": (asset_text("hooks/collection_cases/pushalias.prpl"), "91 11 90 90 90 90 90\n"),
}

# The two text keys in setcollide have the same complete 32-bit FNV-1a hash.
SETS = {
    "setalias": (
        asset_text("hooks/collection_cases/setalias.prpl"),
        "[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] [0, 1, 2, 3, 4, 5, 6, 7, 8] [0, 1, 2, 3, 4, 5, 6, 7, 8] [0, 1, 2, 3, 4, 5, 6, 7, 8] false\n[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] [3, 7] [0, 1, 2, 4, 5, 6, 8, 9]\n[0, 1, 2, 3, 4, 5, 6, 7, 9] true 9\n",
    ),
    "setmixed": (
        asset_text("hooks/collection_cases/setmixed.prpl"),
        "[1, \"1\", true, \"true\", 1.0, 0.0, null, { x: 7 }, [1, 2]] 9\nfalse true true\n",
    ),
    "setwrites": (
        asset_text("hooks/collection_cases/setwrites.prpl"),
        "[2, 1, 5]\n[5, 1, 2]\n[5, 1, 2]\n[5, 1, 2, 3] [5, 1, 2, 3, 4]\n",
    ),
    "setself": (
        asset_text("hooks/collection_cases/setself.prpl"),
        "[\"k0\", \"k1\", \"k2\", \"k3\", \"k4\", \"k5\", \"k6\", \"k7\", \"k8\"]\n[\"k0\", \"k1\", \"k2\", \"k3\", \"k4\", \"k5\", \"k6\", \"k7\", \"k8\", [\"k0\", \"k1\", \"k2\", \"k3\", \"k4\", \"k5\", \"k6\", \"k7\", \"k8\"]]\n",
    ),
    "setcollide": (
        asset_text("hooks/collection_cases/setcollide.prpl"),
        "202 liquid costarring true true\n201 false true liquid\n",
    ),
    "setcap": (
        asset_text("hooks/collection_cases/setcap.prpl"),
        "257 256 256 false\n",
    ),
    "setreplace": (
        asset_text("hooks/collection_cases/setreplace.prpl"),
        "[1, 9, 0] [0, 1] false true\n",
    ),
}

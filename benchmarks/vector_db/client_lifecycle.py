"""Exercise the durable collection lifecycle with the official REST client."""

from hashlib import sha256
from io import BytesIO
from uuid import uuid4

import httpx

from qdrant_client import QdrantClient, models


def exercise(client, port):
    name = "client_" + uuid4().hex
    vectors = models.VectorParams(size=7, distance=models.Distance.COSINE)
    quant = models.ScalarQuantization(scalar=models.ScalarQuantizationConfig(
        type=models.ScalarType.INT8, quantile=0.99, always_ram=True))
    assert client.create_collection(collection_name=name, vectors_config=vectors, quantization_config=quant)
    assert client.get_collection(name).config.quantization_config.scalar.quantile == 0.99
    assert name in {entry.name for entry in client.get_collections().collections}
    assert client.get_collection(name).points_count == 0
    identifier = str(uuid4())
    first = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    second = first[::-1]
    record = models.PointStruct(id=identifier, vector=first, payload={"name": "first"})
    batch = models.Batch(ids=[41, 42], vectors=[second, [-x for x in first]])
    for data in ([record], batch):
        result = client.upsert(collection_name=name, points=data, wait=True)
        assert result.status == models.UpdateStatus.COMPLETED
    assert client.get_collection(name).points_count == 3
    index = client.create_payload_index(name, field_name="name", field_schema=models.PayloadSchemaType.KEYWORD, wait=True)
    assert index.status == models.UpdateStatus.COMPLETED
    assert client.get_collection(name).payload_schema["name"].points == 1
    condition = models.FieldCondition(key="name", match=models.MatchValue(value="first"))
    selection = models.Filter(must=[condition])
    verify_pages(client, name, record, selection)
    verify_search(client, name, record, selection, second)
    verify_payloads(client, name, identifier, selection)
    deleted = client.delete(name, points_selector=models.PointIdsList(points=[41]), wait=True)
    assert deleted.status == models.UpdateStatus.COMPLETED
    assert client.get_collection(name).points_count == 2
    assert client.retrieve(name, ids=[41]) == []
    page, cursor = client.scroll(name, offset=41, limit=1)
    assert [row.id for row in page] == [42] and cursor == identifier
    print("qdrant-client: retrieve, filtered count, scroll, mixed IDs and deletion passed.")
    assert [point.id for point in client.query_points(name, query=first).points] == [identifier, 42]
    verify_snapshots(client, name, port)
    verify_unsigned(client, name, first)
    assert client.delete_collection(name)
    assert name not in {entry.name for entry in client.get_collections().collections}
    print(f"qdrant-client REST {port}: lifecycle, UUID record, integer batch, wait=true, index, filtered search, universal query and delete passed.")


def verify_snapshots(client, name, port):
    snapshot = client.create_snapshot(name, wait=True)
    assert client.list_snapshots(name) == [snapshot]
    url = f"http://127.0.0.1:{port}/collections/{name}/snapshots/{snapshot.name}"
    response = httpx.get(url, headers={"api-key": "private-test-key"}, trust_env=False)
    response.raise_for_status()
    assert sha256(response.content).hexdigest() == snapshot.checksum
    assert client.delete_collection(name)
    result = client.http.snapshots_api.recover_from_uploaded_snapshot(
        collection_name=name, wait=True, priority=models.SnapshotPriority.SNAPSHOT,
        checksum=snapshot.checksum, snapshot=BytesIO(response.content))
    assert result.result and client.get_collection(name).points_count == 2
    assert client.delete_snapshot(name, snapshot.name)
    full = client.create_full_snapshot(wait=True)
    assert client.list_full_snapshots() == [full]
    assert client.delete_full_snapshot(full.name)
    print("qdrant-client: collection snapshot, checksum, multipart recovery and full snapshot lifecycle passed.")


def verify_unsigned(client, name, vector):
    ids = [2**63 - 1, 2**63, 2**64 - 2, 2**64 - 1]
    batch = models.Batch(ids=ids[:2], vectors=[vector, vector])
    records = [models.PointStruct(id=i, vector=vector, payload={"copy": i}) for i in ids[2:]]
    for data in (batch, records, batch, records):
        client.upsert(name, points=data, wait=True)
    assert client.count(name, exact=True).count == 6
    points = client.retrieve(name, ids=ids, with_payload=True)
    assert [row.id for row in points] == ids
    assert [row.payload["copy"] for row in points[2:]] == ids[2:]
    page, cursor = client.scroll(name, offset=ids[0], limit=3)
    assert [row.id for row in page] == ids[:3] and cursor == ids[-1]
    assert set(ids) <= {row.id for row in client.query_points(name, query=vector, limit=6).points}
    client.delete(name, points_selector=models.PointIdsList(points=ids), wait=True)
    assert client.retrieve(name, ids=ids) == []
    print("qdrant-client: unsigned 64-bit batch, record, replacement, payload, scroll, search and delete passed.")


def verify_pages(client, name, record, selection):
    identifier, first = record.id, record.vector
    assert client.count(name, exact=True).count == 3
    assert client.count(name, count_filter=selection, exact=True).count == 1
    retrieved = client.retrieve(name, ids=[42, 999, identifier], with_payload=True, with_vectors=True)
    assert [point.id for point in retrieved] == [42, identifier]
    assert retrieved[1].payload == record.payload and retrieved[1].vector == first
    single = client.http.client.request(type_=dict, method="GET", url=f"/collections/{name}/points/{identifier}")
    assert single["result"]["id"] == identifier and single["result"]["vector"] == first
    page, cursor = client.scroll(name, limit=1, with_payload=False)
    assert [row.id for row in page] == [41] and cursor == 42
    page, cursor = client.scroll(name, offset=cursor, limit=2, with_vectors=True)
    assert [row.id for row in page] == [42, identifier] and cursor is None
    page, cursor = client.scroll(name, scroll_filter=selection, limit=1)
    assert [row.id for row in page] == [identifier] and cursor is None


def verify_search(client, name, record, selection, second):
    identifier, first = record.id, record.vector
    legacy = client.http.client.request(
        type_=dict, method="POST", url=f"/collections/{name}/points/search",
        json={"vector": second, "filter": selection.model_dump(exclude_none=True, mode="json"), "limit": 3},
    )
    assert legacy["status"] == "ok" and [hit["id"] for hit in legacy["result"]] == [identifier]
    filtered = client.query_points(name, query=second, query_filter=selection, limit=3)
    assert [point.id for point in filtered.points] == [identifier]
    hits = client.query_points(name, query=first, limit=3, with_payload=True, with_vectors=True).points
    assert [point.id for point in hits] == [identifier, 41, 42]
    assert [point.score for point in hits] == [1, 0, -1]
    assert hits[0].payload == record.payload and hits[0].vector == first
    params = models.SearchParams(hnsw_ef=64, exact=False)
    threshold = client.query_points(name, query=first, score_threshold=0.5, search_params=params, limit=3)
    assert [point.id for point in threshold.points] == [identifier]
    page = client.query_points(name, query=first, offset=1, limit=1, search_params=params)
    assert [point.id for point in page.points] == [41]


def verify_payloads(client, name, identifier, selection):
    def payload():
        return client.retrieve(name, ids=[identifier], with_payload=True)[0].payload

    client.set_payload(name, {"city": "Sofia", "active": True}, [identifier], wait=True)
    assert payload() == {"name": "first", "city": "Sofia", "active": True}
    client.delete_payload(name, keys=["active"], points=selection, wait=True)
    assert payload() == {"name": "first", "city": "Sofia"}
    client.overwrite_payload(name, {"name": "other"}, selection, wait=True)
    assert payload() == {"name": "other"}
    assert client.count(name, count_filter=selection).count == 0
    client.clear_payload(name, points_selector=[identifier], wait=True)
    assert payload() == {}, payload()
    client.delete_payload_index(name, field_name="name", wait=True)
    assert "name" not in client.get_collection(name).payload_schema
    client.create_payload_index(name, field_name="name", field_schema=models.PayloadSchemaType.KEYWORD, wait=True)
    assert client.count(name, count_filter=selection).count == 0
    extra = models.PointStruct(id=43, vector=[1.0] * 7, payload={"name": "first"})
    client.upsert(name, points=[extra], wait=True)
    assert client.count(name, count_filter=selection).count == 1
    client.delete(name, points_selector=selection, wait=True)
    assert client.retrieve(name, ids=[43]) == []
    client.delete(name, points_selector=selection, wait=True)
    client.overwrite_payload(name, {"age": 20, "weight": 4.5}, [identifier], wait=True)
    for field, kind in [("age", models.PayloadSchemaType.INTEGER), ("weight", models.PayloadSchemaType.FLOAT)]:
        for _ in range(2):
            client.create_payload_index(name, field_name=field, field_schema=kind, wait=True)
            assert client.get_collection(name).payload_schema[field].points == 1
            client.delete_payload_index(name, field_name=field, wait=True)
            assert field not in client.get_collection(name).payload_schema
    print("qdrant-client: merge, remove, overwrite, clear, index recreation and filter deletion passed.")


if __name__ == "__main__":
    port = 6333
    local = QdrantClient(host="127.0.0.1", port=port, prefer_grpc=False, https=False, check_compatibility=False,
                      api_key="private-test-key", trust_env=False)
    try:
        exercise(local, port)
    finally:
        local.close()

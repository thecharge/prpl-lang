import {serve} from "@hono/node-server";
import {Hono} from "hono";
import express from "express";

const [engine, addr] = process.argv.slice(2);
const [hostname, port] = addr.split(":");
const paths = ["/items/new", "/items/:id", "/healthz"];
function render(path, route, value) {
  const index = route === 2 ? 3 : route === 1 && !/^\d+$/.test(value) ? 2 : route;
  return index + " " + path;
}
if (engine === "express") {
  const app = express();
  app.disable("etag");
  app.disable("x-powered-by");
  paths.forEach((path, i) => app.get(path, (req, res) =>
    res.type("text/plain").send(render(req.path, i, req.params.id))));
  app.use((req, res) => res.status(404).type("text/plain").send(req.path));
  app.listen(Number(port), hostname);
} else if (engine === "hono") {
  const app = new Hono();
  paths.forEach((path, i) => app.get(path, c =>
    c.text(render(c.req.path, i, c.req.param("id")))));
  app.notFound(c => c.text(c.req.path, 404));
  serve({fetch: app.fetch, hostname, port: Number(port)});
} else throw new Error("Unknown comparison target");

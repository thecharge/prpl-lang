export async function loadShader(name) {
  const response = await fetch(new URL(name, import.meta.url));
  if (!response.ok) throw new Error("Cannot load shader " + name);
  return response.text();
}

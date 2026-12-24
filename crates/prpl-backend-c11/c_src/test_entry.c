/* This code is placed before the selected test and its initializers. A new
 * private path is allocated for each trial, independent of its output. */
#ifdef PRPL_TEST_WITNESS
{
    const char *path = getenv(PRPL_ENV_TEST_ENGINE);
    FILE *receipt = path ? fopen(path, "wb") : NULL;
    if (!receipt)
        return 3;
#if defined(PRPL_MEM_ENGINE_SLAB)
    int observed = fputs("slab", receipt);
#elif defined(PRPL_MEM_ENGINE_TREE)
    int observed = fputs("tree", receipt);
#else
#error "A hosted test must select a memory backend"
#endif
    if (fclose(receipt) != 0 || observed < 0)
        return 3;
}
#endif

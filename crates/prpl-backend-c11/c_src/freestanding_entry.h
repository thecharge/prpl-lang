/* Freestanding hosts run one program with an empty argument list. */
#define main(...) prpl_freestanding_main(void)
#define _c_argc 1
#define _c_argv ((char *[]){"prpl", NULL})
